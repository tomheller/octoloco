//! Detail sync loop (S2, S11, S14): fetch PR detail only for PRs that
//! changed since their detail was last stored, in bounded batches.
//!
//! * Selection (S2): a stored PR is fetched when it has no recorded detail
//!   version, when its discovered `remote_updated_at` is newer than the
//!   `updatedAt` its detail was fetched at, when its known head sha differs
//!   from the recorded one (and the detail is no newer), or when the caller
//!   names it as opened. Nothing else reaches `gh`, so a run with nothing
//!   changed makes no gh call.
//! * The version a PR's detail was fetched at lives in `sync_state` under
//!   scope `detail:<node id>` (`etag` = `updatedAt`, `cursor` = head sha),
//!   written inside the same transaction as the detail rows.
//! * Batches (S11): at most [`MAX_BATCH`] PRs per query, via
//!   `gh::detail::fetch_batch` (one aliased query by node id).
//! * Transactions (S14): each batch is stored with `store_detail_then` in
//!   one transaction whose after-hook records the versions and runs the
//!   caller's `pr_derived` recompute. A failing batch (gh or DB) rolls back
//!   only itself; the other batches are still fetched and stored, and the
//!   failed PRs stay selected for the next run.
//! * Changed files (U9): each PR's fetched files replace its `pr_file` rows
//!   and its `files_total` is stored as `pull_request.changed_files`, in the
//!   same transaction as its other detail. A truncated list (more files than
//!   one page) stores the page it got; readers see it is truncated because
//!   `changed_files` exceeds the stored rows. Truncation never fails a run.
//!
//! Read-only against GitHub (only `GhClient::graphql` detail queries), no
//! shell strings, and nothing here logs.

use std::collections::HashSet;

use rusqlite::{Connection, Transaction, params};

use crate::db::detail::{
    CHECK_CONCLUSIONS, CHECK_STATUSES, CheckRunRow, CommentRow, DetailBatch, EventRow,
    MAX_NAME_CHARS, PrDetail as DetailRow, ReviewRow, ThreadRow, is_https_url, plain_path,
    store_detail_then,
};
use crate::db::discovery::is_user_login;
use crate::db::pr_files::{PrFileRow, set_pr_files_total, store_pr_files_in};
use crate::db::{Db, DbError, DbResult, talk};
use crate::gh::client::GhClient;
use crate::gh::detail::{
    Actor, ChangedFile, Comment, EventKind, MAX_BATCH, PrDetail, ReviewState, fetch_batch,
    node_id_ok,
};
use crate::gh::error::GhError;

/// `sync_state` scope prefix for a PR's recorded detail version.
pub const DETAIL_SCOPE_PREFIX: &str = "detail:";

/// The `sync_state` scope holding `pr`'s recorded detail version.
pub fn detail_scope(pr: &str) -> String {
    format!("{DETAIL_SCOPE_PREFIX}{pr}")
}

/// Why one batch failed.
#[derive(Debug, thiserror::Error)]
pub enum DetailSyncError {
    #[error(transparent)]
    Gh(#[from] GhError),
    #[error(transparent)]
    Db(#[from] DbError),
}

/// One batch's result: the PR ids it held and how many were stored.
#[derive(Debug)]
pub struct BatchOutcome {
    pub ids: Vec<String>,
    pub result: Result<usize, DetailSyncError>,
}

/// What one detail run did.
#[derive(Debug, Default)]
pub struct DetailRun {
    /// Every batch sent, in order; none holds more than [`MAX_BATCH`] ids.
    pub batches: Vec<BatchOutcome>,
    /// Selected PRs whose node id fails `gh::detail::node_id_ok`; never sent.
    pub skipped: Vec<String>,
}

impl DetailRun {
    /// PRs stored by this run.
    pub fn stored(&self) -> usize {
        self.batches
            .iter()
            .filter_map(|b| b.result.as_ref().ok())
            .sum()
    }
}

/// S2: the stored PRs whose detail must be fetched, opened ones first
/// (in the given order), then changed ones by most recent update. Opened
/// ids that are not stored are ignored; each id appears once. A PR whose
/// detail is newer than what the search last listed is up to date.
pub fn changed_prs(conn: &Connection, opened: &[String]) -> DbResult<Vec<String>> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut is_stored = conn.prepare("SELECT 1 FROM pull_request WHERE node_id = ?1")?;
    for id in opened {
        if is_stored.exists([id])? && seen.insert(id.clone()) {
            out.push(id.clone());
        }
    }
    let mut stmt = conn.prepare(
        "SELECT pr.node_id FROM pull_request pr
         LEFT JOIN sync_state s ON s.scope = ?1 || pr.node_id
         WHERE pr.detail_fetched_at IS NULL
            OR s.scope IS NULL
            OR s.etag IS NULL
            OR s.etag < pr.remote_updated_at
            OR (pr.head_sha IS NOT NULL AND s.cursor IS NOT lower(pr.head_sha)
                AND s.etag <= pr.remote_updated_at)
         ORDER BY pr.remote_updated_at DESC, pr.node_id",
    )?;
    let rows = stmt.query_map([DETAIL_SCOPE_PREFIX], |r| r.get::<_, String>(0))?;
    for id in rows {
        let id = id?;
        if seen.insert(id.clone()) {
            out.push(id);
        }
    }
    Ok(out)
}

/// Records the version (`updatedAt`, head sha) each PR's detail was
/// fetched at. Runs inside the batch's transaction.
pub(crate) fn record_versions(tx: &Transaction, prs: &[PrDetail], now: &str) -> DbResult<()> {
    let mut stmt = tx.prepare(
        "INSERT INTO sync_state (scope, last_started, last_success, last_error, cursor, etag)
         VALUES (?1, ?2, ?2, NULL, ?3, ?4)
         ON CONFLICT(scope) DO UPDATE SET
           last_started = excluded.last_started, last_success = excluded.last_success,
           last_error = NULL, cursor = excluded.cursor, etag = excluded.etag",
    )?;
    for p in prs {
        stmt.execute(params![
            detail_scope(&p.node_id),
            now,
            p.head_sha.to_ascii_lowercase(),
            p.updated_at
        ])?;
    }
    Ok(())
}

/// The `pr_file` row for one fetched file. Line counts above `u32::MAX`
/// saturate.
pub fn file_row(f: &ChangedFile) -> PrFileRow {
    PrFileRow {
        path: f.path.clone(),
        additions: u32::try_from(f.additions).unwrap_or(u32::MAX),
        deletions: u32::try_from(f.deletions).unwrap_or(u32::MAX),
        status: f.change_type.as_status().into(),
    }
}

/// U9: replaces each PR's stored files with the fetched page and stores
/// its total file count. Runs inside the batch's transaction, so the files
/// commit or roll back with the PR's other detail. A truncated page is
/// stored as is.
pub(crate) fn store_files(tx: &Transaction, prs: &[PrDetail]) -> DbResult<()> {
    for p in prs {
        let rows: Vec<PrFileRow> = p.files.iter().map(file_row).collect();
        store_pr_files_in(tx, &p.node_id, &rows)?;
        set_pr_files_total(tx, &p.node_id, p.files_total)?;
    }
    Ok(())
}

/// U78: stores what was written about each PR in full, and whether it comes
/// from a fork. Runs inside the batch's transaction, after its rows.
pub(crate) fn store_talk(tx: &Transaction, prs: &[PrDetail]) -> DbResult<()> {
    for p in prs {
        let t = talk::Talk {
            body: &p.body,
            reviews: p.reviews.iter().map(|r| (&*r.id, &*r.body)).collect(),
            comments: p
                .comments
                .iter()
                .filter_map(|c| Some((&*c.id, c.markdown.as_deref()?)))
                .collect(),
            threads_total: p.threads_total,
            comments_total: p.comments_total,
            is_fork: p.is_fork,
        };
        talk::store(tx, &p.node_id, &t)?;
    }
    Ok(())
}

/// The actor's login; `None` for a deleted account and for a name outside the
/// login allow-list, which would otherwise fail the PR's whole batch.
fn login(a: &Option<Actor>) -> Option<String> {
    a.as_ref()
        .map(|a| a.login.clone())
        .filter(|l| is_user_login(l))
}

/// A word the table knows; `None` for one GitHub added since.
fn known(word: Option<&String>, words: &[&str]) -> Option<String> {
    word.filter(|w| words.contains(&w.as_str())).cloned()
}

/// A check's name as the table takes it: no control characters, cut to length.
fn check_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_NAME_CHARS)
        .collect();
    if clean.is_empty() {
        "unnamed check".into()
    } else {
        clean
    }
}

/// The review and comment events (I3): the timeline query carries neither, and
/// without them nobody's answer would bring a done PR back. Each has the id of
/// the review or comment it stands for.
fn talk_events(p: &PrDetail) -> Vec<EventRow> {
    let row = |id: &str, kind: &str, who: &Option<Actor>, at: &str| EventRow {
        id: id.to_string(),
        kind: kind.into(),
        actor_login: login(who),
        actor_is_bot: who.as_ref().is_some_and(|a| a.is_bot),
        occurred_at: at.to_string(),
        head_sha: None,
        payload: None,
    };
    let reviews = p.reviews.iter().filter_map(|r| {
        let at = r.submitted_at.as_deref()?;
        (r.state != ReviewState::Pending).then(|| row(&r.id, "REVIEW", &r.author, at))
    });
    let comments = p
        .comments
        .iter()
        .chain(p.threads.iter().flat_map(|t| &t.comments))
        .map(|c| row(&c.id, "COMMENT", &c.author, &c.created_at));
    reviews.chain(comments).collect()
}

fn review_state(s: ReviewState) -> &'static str {
    match s {
        ReviewState::Approved => "APPROVED",
        ReviewState::ChangesRequested => "CHANGES_REQUESTED",
        ReviewState::Commented => "COMMENTED",
        ReviewState::Dismissed => "DISMISSED",
        ReviewState::Pending => "PENDING",
    }
}

fn event_kind(k: EventKind) -> &'static str {
    match k {
        EventKind::CommitPushed => "COMMIT_PUSHED",
        EventKind::ForcePushed => "FORCE_PUSHED",
        EventKind::ReviewRequested => "REVIEW_REQUESTED",
        EventKind::ReadyForReview => "READY_FOR_REVIEW",
        EventKind::Merged => "MERGED",
        EventKind::Closed => "CLOSED",
        EventKind::Reopened => "REOPENED",
    }
}

fn comment_row(c: &Comment) -> CommentRow {
    CommentRow {
        id: c.id.clone(),
        author_login: login(&c.author),
        body: Some(c.body.clone()),
        url: Some(c.url.clone()),
        created_at: c.created_at.clone(),
    }
}

/// The db rows for one fetched PR.
pub fn to_rows(p: &PrDetail) -> DetailRow {
    DetailRow {
        pr_node_id: p.node_id.clone(),
        reviews: p
            .reviews
            .iter()
            .map(|r| ReviewRow {
                id: r.id.clone(),
                author_login: login(&r.author),
                state: review_state(r.state).into(),
                commit_sha: r.commit_sha.clone(),
                submitted_at: r.submitted_at.clone(),
            })
            .collect(),
        threads: p
            .threads
            .iter()
            .map(|t| ThreadRow {
                id: t.id.clone(),
                path: Some(t.path.clone()).filter(|p| plain_path(p)),
                line: t.line.filter(|l| *l >= 1),
                old_side: t.old_side,
                start_line: t.start_line.filter(|l| *l >= 1),
                start_old_side: t.start_old_side,
                is_resolved: t.is_resolved,
                is_outdated: t.is_outdated,
                comments: t.comments.iter().map(comment_row).collect(),
            })
            .collect(),
        comments: p.comments.iter().map(comment_row).collect(),
        check_runs: p
            .check_runs
            .iter()
            .map(|c| CheckRunRow {
                id: c.id.clone(),
                head_sha: p.head_sha.clone(),
                name: check_name(&c.name),
                status: known(Some(&c.status), &CHECK_STATUSES),
                conclusion: known(c.conclusion.as_ref(), &CHECK_CONCLUSIONS),
                is_required: None,
                // Some CI servers link over plain http; the check is kept without it.
                details_url: c.details_url.clone().filter(|u| is_https_url(u)),
                completed_at: c.completed_at.clone(),
            })
            .collect(),
        events: p
            .events
            .iter()
            .map(|e| EventRow {
                id: e.id.clone(),
                kind: event_kind(e.kind).into(),
                actor_login: login(&e.actor),
                actor_is_bot: e.actor.as_ref().is_some_and(|a| a.is_bot),
                occurred_at: e.occurred_at.clone(),
                head_sha: e.head_sha.clone(),
                payload: None,
            })
            .chain(talk_events(p))
            .collect(),
    }
}

/// Fetches and stores one batch in one transaction (S14): detail rows, then
/// the changed files (U9), the recorded versions and `recompute` in the
/// after-hook, then commit.
async fn sync_batch<C, R>(
    c: &C,
    db: &Db,
    ids: &[String],
    now: &str,
    recompute: &R,
) -> Result<usize, DetailSyncError>
where
    C: GhClient,
    R: Fn(&Transaction, &[String]) -> DbResult<()>,
{
    let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
    let fetched = fetch_batch(c, &refs).await?;
    let batch = DetailBatch {
        prs: fetched.iter().map(to_rows).collect(),
    };
    db.write(|conn| {
        store_detail_then(conn, &batch, now, |tx, stored| {
            store_files(tx, &fetched)?;
            store_talk(tx, &fetched)?;
            record_versions(tx, &fetched, now)?;
            recompute(tx, stored)
        })
    })?;
    Ok(fetched.len())
}

/// Runs one detail sync: selects the changed and opened PRs
/// ([`changed_prs`]), fetches them in batches of at most [`MAX_BATCH`] and
/// stores each batch in its own transaction, calling `recompute` (the
/// `pr_derived` recompute) inside it with the batch's PR ids. A failed
/// batch is reported in its outcome and the loop moves on. `now` is the
/// `YYYY-MM-DDTHH:MM:SSZ` time stamped on the stored rows.
///
/// Errs only if the selection itself cannot be read.
pub async fn sync_details<C, R>(
    c: &C,
    db: &Db,
    opened: &[String],
    now: &str,
    recompute: R,
) -> Result<DetailRun, DbError>
where
    C: GhClient,
    R: Fn(&Transaction, &[String]) -> DbResult<()>,
{
    sync_details_scoped(c, db, opened, now, recompute, super::scope::Scope::All).await
}

/// [`sync_details`] for the PRs one account owns (see `sync::scope`).
pub async fn sync_details_scoped<C, R>(
    c: &C,
    db: &Db,
    opened: &[String],
    now: &str,
    recompute: R,
    scope: super::scope::Scope,
) -> Result<DetailRun, DbError>
where
    C: GhClient,
    R: Fn(&Transaction, &[String]) -> DbResult<()>,
{
    let selected = db.read(|conn| {
        let all = changed_prs(conn, opened)?;
        super::scope::retain_covered(conn, scope, all)
    })?;
    let (ok, skipped): (Vec<String>, Vec<String>) =
        selected.into_iter().partition(|id| node_id_ok(id));
    let mut run = DetailRun {
        batches: Vec::new(),
        skipped,
    };
    for chunk in ok.chunks(MAX_BATCH) {
        let result = sync_batch(c, db, chunk, now, &recompute).await;
        run.batches.push(BatchOutcome {
            ids: chunk.to_vec(),
            result,
        });
    }
    Ok(run)
}
