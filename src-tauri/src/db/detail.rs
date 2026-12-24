//! Detail sync writer (S12, S14, D1): reviews, review threads, comments,
//! check runs and `pr_event` rows for PRs already stored by discovery.
//!
//! * One transaction covers the whole batch: every PR's rows are written,
//!   then the caller's `after` hook runs (where `pr_derived` is recomputed),
//!   then the batch commits. Any error anywhere rolls everything back.
//! * Reviews, threads, comments and check runs are replaced per PR: rows the
//!   batch no longer carries are deleted, the rest are updated in place.
//! * `pr_event` rows are history: they are upserted by id (a re-run writes
//!   identical rows) and never deleted here, so resurfacing keeps its past.
//!   A commit first seen after an earlier read is dated no earlier than it.
//! * `pr_local_state` is never read or written, and no `pull_request` row is
//!   inserted, replaced or deleted (only `detail_fetched_at` is set).
//!
//! Every text input is checked against an allow-list before any write.
//! Logins keep their display case, like `pull_request.author_login`; every
//! login comparison in SQL folds both sides with `lower()` (0005, 0006).
//! Head SHAs are folded to lower case. Plain row types; no gh types.

use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::discovery::is_user_login;
use super::writers::now_iso;
use super::{Db, DbError, DbResult};

#[cfg(test)]
mod detail_tests;

/// Longest stored comment preview, in characters.
pub const MAX_BODY_PREVIEW_CHARS: usize = 280;
/// Longest node id (or synthetic event id) accepted, in bytes.
pub const MAX_ID_LEN: usize = 200;
/// Longest URL accepted, in bytes.
pub const MAX_URL_LEN: usize = 2048;
/// Longest file path accepted, in bytes.
pub const MAX_PATH_LEN: usize = 4096;
/// Longest check run name accepted, in characters.
pub const MAX_NAME_CHARS: usize = 255;
/// Longest event payload accepted, in bytes.
pub const MAX_PAYLOAD_LEN: usize = 2048;

/// Review states GitHub reports.
pub const REVIEW_STATES: [&str; 5] = [
    "APPROVED",
    "CHANGES_REQUESTED",
    "COMMENTED",
    "DISMISSED",
    "PENDING",
];
/// Check run statuses GitHub reports.
pub const CHECK_STATUSES: [&str; 6] = [
    "QUEUED",
    "IN_PROGRESS",
    "COMPLETED",
    "WAITING",
    "PENDING",
    "REQUESTED",
];
/// Check run conclusions GitHub reports.
pub const CHECK_CONCLUSIONS: [&str; 9] = [
    "SUCCESS",
    "FAILURE",
    "NEUTRAL",
    "CANCELLED",
    "SKIPPED",
    "TIMED_OUT",
    "ACTION_REQUIRED",
    "STALE",
    "STARTUP_FAILURE",
];
/// `pr_event.kind` values (see 0001_init.sql).
pub const EVENT_KINDS: [&str; 12] = [
    "COMMIT_PUSHED",
    "FORCE_PUSHED",
    "REVIEW",
    "COMMENT",
    "REVIEW_REQUESTED",
    "READY_FOR_REVIEW",
    "CHECK_FAILED",
    "CHECK_PASSED",
    "MERGED",
    "CLOSED",
    "REOPENED",
    "CONFLICT",
];

/// One review on a PR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewRow {
    pub id: String,
    pub author_login: Option<String>,
    pub state: String,
    pub commit_sha: Option<String>,
    pub submitted_at: Option<String>,
}

/// One comment: PR-level, or inside a review thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentRow {
    pub id: String,
    pub author_login: Option<String>,
    /// Full body; stored as a preview of at most [`MAX_BODY_PREVIEW_CHARS`].
    pub body: Option<String>,
    pub url: Option<String>,
    pub created_at: String,
}

/// One review thread and its comments. Root author, last comment and
/// comment count are derived from `comments`, not taken from input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadRow {
    pub id: String,
    pub path: Option<String>,
    pub line: Option<i64>,
    /// The line is one of the old version.
    pub old_side: bool,
    /// The first line, for a thread on several.
    pub start_line: Option<i64>,
    pub start_old_side: bool,
    pub is_resolved: bool,
    pub is_outdated: bool,
    pub comments: Vec<CommentRow>,
}

/// One check run on the PR's head.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckRunRow {
    pub id: String,
    pub head_sha: String,
    pub name: String,
    pub status: Option<String>,
    pub conclusion: Option<String>,
    pub is_required: Option<bool>,
    pub details_url: Option<String>,
    pub completed_at: Option<String>,
}

/// One timeline event. `actor_is_bot` is stored as given, or true when the
/// login carries the `[bot]` suffix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventRow {
    pub id: String,
    pub kind: String,
    pub actor_login: Option<String>,
    pub actor_is_bot: bool,
    pub occurred_at: String,
    pub head_sha: Option<String>,
    /// A small JSON object, at most [`MAX_PAYLOAD_LEN`] bytes.
    pub payload: Option<String>,
}

/// Everything detail sync fetched for one PR.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PrDetail {
    pub pr_node_id: String,
    pub reviews: Vec<ReviewRow>,
    pub threads: Vec<ThreadRow>,
    /// PR-level comments (not in a thread).
    pub comments: Vec<CommentRow>,
    pub check_runs: Vec<CheckRunRow>,
    pub events: Vec<EventRow>,
}

/// A batch of PR details, stored in one transaction.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DetailBatch {
    pub prs: Vec<PrDetail>,
}

fn bad(pr: &str, field: &'static str, why: &'static str) -> DbError {
    DbError::InvalidDetail {
        pr: pr.to_string(),
        field,
        why,
    }
}

/// Allow-list for node ids and synthetic event ids: 1..=[`MAX_ID_LEN`]
/// bytes of ASCII letters, digits and `_ - = + / : .`.
pub fn is_node_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_ID_LEN
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-=+/:.".contains(&b))
}

/// GitHub timestamps: exactly `YYYY-MM-DDTHH:MM:SSZ`.
pub fn is_timestamp(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 20
        && b.iter().enumerate().all(|(i, &c)| match i {
            4 | 7 => c == b'-',
            10 => c == b'T',
            13 | 16 => c == b':',
            19 => c == b'Z',
            _ => c.is_ascii_digit(),
        })
}

/// A git SHA (40 or 64 hex digits, any case); folded to lower case.
fn sha(pr: &str, field: &'static str, s: &str) -> DbResult<String> {
    if (s.len() == 40 || s.len() == 64) && s.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(s.to_ascii_lowercase())
    } else {
        Err(bad(pr, field, "not a git sha"))
    }
}

fn opt_sha(pr: &str, field: &'static str, s: Option<&String>) -> DbResult<Option<String>> {
    s.map(|s| sha(pr, field, s)).transpose()
}

fn id(pr: &str, field: &'static str, s: &str) -> DbResult<()> {
    if is_node_id(s) {
        Ok(())
    } else {
        Err(bad(pr, field, "not a node id"))
    }
}

fn login(pr: &str, field: &'static str, s: Option<&String>) -> DbResult<()> {
    match s {
        Some(l) if !is_user_login(l) => Err(bad(pr, field, "not a GitHub login")),
        _ => Ok(()),
    }
}

fn time(pr: &str, field: &'static str, s: &str) -> DbResult<()> {
    if is_timestamp(s) {
        Ok(())
    } else {
        Err(bad(pr, field, "not a YYYY-MM-DDTHH:MM:SSZ timestamp"))
    }
}

fn opt_time(pr: &str, field: &'static str, s: Option<&String>) -> DbResult<()> {
    s.map_or(Ok(()), |s| time(pr, field, s))
}

fn one_of(pr: &str, field: &'static str, s: &str, allowed: &[&str]) -> DbResult<()> {
    if allowed.contains(&s) {
        Ok(())
    } else {
        Err(bad(pr, field, "not an allowed value"))
    }
}

/// An https URL of printable ASCII, within a length.
pub fn is_https_url(u: &str) -> bool {
    u.starts_with("https://") && u.len() <= MAX_URL_LEN && u.bytes().all(|b| b.is_ascii_graphic())
}

fn url(pr: &str, field: &'static str, s: Option<&String>) -> DbResult<()> {
    match s {
        Some(u) if !is_https_url(u) => Err(bad(pr, field, "not an https URL")),
        _ => Ok(()),
    }
}

/// Free text with no control characters, within a length.
fn plain_text(s: &str, max_bytes: usize) -> bool {
    !s.is_empty() && s.len() <= max_bytes && !s.chars().any(char::is_control)
}

/// A file path the tables take.
pub fn plain_path(p: &str) -> bool {
    plain_text(p, MAX_PATH_LEN)
}

/// Comment preview: control characters other than newline and tab are
/// dropped, then the text is cut to [`MAX_BODY_PREVIEW_CHARS`] characters.
pub fn body_preview(body: &str) -> String {
    body.chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .take(MAX_BODY_PREVIEW_CHARS)
        .collect()
}

/// A login with GitHub's app-account suffix. Only the lower-case `[bot]`
/// passes the login allow-list (as in 0004), so this is an exact match.
fn has_bot_suffix(login: &str) -> bool {
    login.ends_with("[bot]")
}

fn check_comment(pr: &str, c: &CommentRow) -> DbResult<()> {
    id(pr, "comment.id", &c.id)?;
    login(pr, "comment.author_login", c.author_login.as_ref())?;
    url(pr, "comment.url", c.url.as_ref())?;
    time(pr, "comment.created_at", &c.created_at)
}

/// Validates one PR's detail before anything is written for it.
fn check_detail(d: &PrDetail) -> DbResult<()> {
    let pr = d.pr_node_id.as_str();
    if !is_node_id(pr) {
        return Err(bad("<invalid>", "pr_node_id", "not a node id"));
    }
    for r in &d.reviews {
        id(pr, "review.id", &r.id)?;
        login(pr, "review.author_login", r.author_login.as_ref())?;
        one_of(pr, "review.state", &r.state, &REVIEW_STATES)?;
        opt_sha(pr, "review.commit_sha", r.commit_sha.as_ref())?;
        opt_time(pr, "review.submitted_at", r.submitted_at.as_ref())?;
    }
    for t in &d.threads {
        id(pr, "thread.id", &t.id)?;
        if let Some(p) = &t.path
            && !plain_path(p)
        {
            return Err(bad(pr, "thread.path", "not a file path"));
        }
        if t.line.or(t.start_line).is_some_and(|l| l < 1) {
            return Err(bad(pr, "thread.line", "not a line number"));
        }
        for c in &t.comments {
            check_comment(pr, c)?;
        }
    }
    for c in &d.comments {
        check_comment(pr, c)?;
    }
    for c in &d.check_runs {
        id(pr, "check_run.id", &c.id)?;
        sha(pr, "check_run.head_sha", &c.head_sha)?;
        if !plain_text(&c.name, MAX_NAME_CHARS * 4) || c.name.chars().count() > MAX_NAME_CHARS {
            return Err(bad(pr, "check_run.name", "not a check name"));
        }
        if let Some(s) = &c.status {
            one_of(pr, "check_run.status", s, &CHECK_STATUSES)?;
        }
        if let Some(s) = &c.conclusion {
            one_of(pr, "check_run.conclusion", s, &CHECK_CONCLUSIONS)?;
        }
        url(pr, "check_run.details_url", c.details_url.as_ref())?;
        opt_time(pr, "check_run.completed_at", c.completed_at.as_ref())?;
    }
    for e in &d.events {
        id(pr, "event.id", &e.id)?;
        one_of(pr, "event.kind", &e.kind, &EVENT_KINDS)?;
        login(pr, "event.actor_login", e.actor_login.as_ref())?;
        time(pr, "event.occurred_at", &e.occurred_at)?;
        opt_sha(pr, "event.head_sha", e.head_sha.as_ref())?;
        if let Some(p) = &e.payload {
            let is_object = p.len() <= MAX_PAYLOAD_LEN
                && serde_json::from_str::<serde_json::Value>(p).is_ok_and(|v| v.is_object());
            if !is_object {
                return Err(bad(pr, "event.payload", "not a small JSON object"));
            }
        }
    }
    unique(pr, "review.id", d.reviews.iter().map(|r| &r.id))?;
    unique(pr, "thread.id", d.threads.iter().map(|t| &t.id))?;
    unique(
        pr,
        "comment.id",
        d.comments
            .iter()
            .chain(d.threads.iter().flat_map(|t| &t.comments))
            .map(|c| &c.id),
    )?;
    unique(pr, "check_run.id", d.check_runs.iter().map(|c| &c.id))?;
    unique(pr, "event.id", d.events.iter().map(|e| &e.id))
}

fn unique<'a>(
    pr: &str,
    field: &'static str,
    ids: impl Iterator<Item = &'a String>,
) -> DbResult<()> {
    let mut seen = HashSet::new();
    for i in ids {
        if !seen.insert(i) {
            return Err(bad(pr, field, "duplicate id"));
        }
    }
    Ok(())
}

/// Deletes `table` rows of `pr` whose id is not in `keep`.
fn delete_absent<'a>(
    tx: &Transaction,
    table: &str,
    extra: &str,
    pr: &str,
    keep: impl Iterator<Item = &'a String>,
) -> DbResult<()> {
    let keep: Vec<&String> = keep.collect();
    tx.execute(
        &format!(
            "DELETE FROM {table} WHERE pr_id = ?1 {extra}
               AND id NOT IN (SELECT value FROM json_each(?2))"
        ),
        params![pr, serde_json::to_string(&keep)?],
    )?;
    Ok(())
}

fn write_comment(tx: &Transaction, pr: &str, thread: Option<&str>, c: &CommentRow) -> DbResult<()> {
    tx.execute(
        "INSERT INTO comment (id, pr_id, thread_id, author_login, body_preview, url, created_at, mentions)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(id) DO UPDATE SET
           pr_id = excluded.pr_id, thread_id = excluded.thread_id,
           author_login = excluded.author_login, body_preview = excluded.body_preview,
           url = excluded.url, created_at = excluded.created_at, mentions = excluded.mentions",
        params![
            c.id,
            pr,
            thread,
            c.author_login,
            c.body.as_deref().map(body_preview),
            c.url,
            c.created_at,
            c.body.as_deref().and_then(crate::inbox::mention::joined)
        ],
    )?;
    Ok(())
}

/// Thread comments in display order: oldest first, ties by id.
fn ordered(comments: &[CommentRow]) -> Vec<&CommentRow> {
    let mut v: Vec<&CommentRow> = comments.iter().collect();
    v.sort_by(|a, b| (&a.created_at, &a.id).cmp(&(&b.created_at, &b.id)));
    v
}

fn write_thread(tx: &Transaction, pr: &str, t: &ThreadRow) -> DbResult<()> {
    let cs = ordered(&t.comments);
    let root = cs.first().and_then(|c| c.author_login.clone());
    let last = cs.last();
    tx.execute(
        "INSERT INTO review_thread (id, pr_id, path, line, is_resolved, is_outdated,
             root_author_login, last_comment_author, last_comment_at, comment_count,
             on_old_side, start_line, start_on_old_side)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
         ON CONFLICT(id) DO UPDATE SET
           pr_id = excluded.pr_id, path = excluded.path, line = excluded.line,
           is_resolved = excluded.is_resolved, is_outdated = excluded.is_outdated,
           root_author_login = excluded.root_author_login,
           last_comment_author = excluded.last_comment_author,
           last_comment_at = excluded.last_comment_at,
           comment_count = excluded.comment_count,
           on_old_side = excluded.on_old_side, start_line = excluded.start_line,
           start_on_old_side = excluded.start_on_old_side",
        params![
            t.id,
            pr,
            t.path,
            t.line,
            t.is_resolved,
            t.is_outdated,
            root,
            last.and_then(|c| c.author_login.clone()),
            last.map(|c| c.created_at.clone()),
            i64::try_from(cs.len()).unwrap_or(i64::MAX),
            t.old_side,
            t.start_line,
            t.start_old_side
        ],
    )?;
    for c in cs {
        write_comment(tx, pr, Some(&t.id), c)?;
    }
    Ok(())
}

fn write_detail(tx: &Transaction, d: &PrDetail, fetched_at: &str) -> DbResult<()> {
    let pr = d.pr_node_id.as_str();
    // When this PR's detail was read before, if it was.
    let read_at: Option<String> = tx
        .query_row(
            "SELECT detail_fetched_at FROM pull_request WHERE node_id = ?1",
            [pr],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| DbError::UnknownPr(pr.to_string()))?;

    // Remove rows the batch no longer carries. Comments first (thread
    // deletes would cascade to them anyway), then the rest.
    delete_absent(
        tx,
        "comment",
        "",
        pr,
        d.comments
            .iter()
            .chain(d.threads.iter().flat_map(|t| &t.comments))
            .map(|c| &c.id),
    )?;
    delete_absent(tx, "review_thread", "", pr, d.threads.iter().map(|t| &t.id))?;
    delete_absent(tx, "review", "", pr, d.reviews.iter().map(|r| &r.id))?;
    delete_absent(tx, "check_run", "", pr, d.check_runs.iter().map(|c| &c.id))?;

    for r in &d.reviews {
        tx.execute(
            "INSERT INTO review (id, pr_id, author_login, state, commit_sha, submitted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
               pr_id = excluded.pr_id, author_login = excluded.author_login,
               state = excluded.state, commit_sha = excluded.commit_sha,
               submitted_at = excluded.submitted_at",
            params![
                r.id,
                pr,
                r.author_login,
                r.state,
                opt_sha(pr, "review.commit_sha", r.commit_sha.as_ref())?,
                r.submitted_at
            ],
        )?;
    }
    for t in &d.threads {
        write_thread(tx, pr, t)?;
    }
    for c in &d.comments {
        write_comment(tx, pr, None, c)?;
    }
    for c in &d.check_runs {
        tx.execute(
            "INSERT INTO check_run (id, pr_id, head_sha, name, status, conclusion, is_required,
                 details_url, completed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
               pr_id = excluded.pr_id, head_sha = excluded.head_sha, name = excluded.name,
               status = excluded.status, conclusion = excluded.conclusion,
               is_required = excluded.is_required, details_url = excluded.details_url,
               completed_at = excluded.completed_at",
            params![
                c.id,
                pr,
                sha(pr, "check_run.head_sha", &c.head_sha)?,
                c.name,
                c.status,
                c.conclusion,
                c.is_required,
                c.details_url,
                c.completed_at
            ],
        )?;
    }
    for e in &d.events {
        let is_bot = e.actor_is_bot || e.actor_login.as_deref().is_some_and(has_bot_suffix);
        // A commit carries the time it was made, not pushed. One that the last
        // read did not have was pushed after it, whatever its own date says.
        let known = tx
            .prepare_cached("SELECT 1 FROM pr_event WHERE id = ?1")?
            .exists([&e.id])?;
        let at = match &read_at {
            Some(read) if e.kind == "COMMIT_PUSHED" && !known && e.occurred_at < *read => read,
            _ => &e.occurred_at,
        };
        tx.execute(
            "INSERT INTO pr_event (id, pr_id, kind, actor_login, actor_is_bot, occurred_at,
                 head_sha, payload)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET
               pr_id = excluded.pr_id, kind = excluded.kind,
               actor_login = excluded.actor_login, actor_is_bot = excluded.actor_is_bot,
               occurred_at = CASE excluded.kind WHEN 'COMMIT_PUSHED'
                 THEN max(excluded.occurred_at, pr_event.occurred_at)
                 ELSE excluded.occurred_at END,
               head_sha = excluded.head_sha, payload = excluded.payload",
            params![
                e.id,
                pr,
                e.kind,
                e.actor_login,
                is_bot,
                at,
                opt_sha(pr, "event.head_sha", e.head_sha.as_ref())?,
                e.payload
            ],
        )?;
    }
    tx.execute(
        "UPDATE pull_request SET detail_fetched_at = ?2 WHERE node_id = ?1",
        params![pr, fetched_at],
    )?;
    Ok(())
}

/// Stores a detail batch in one transaction with no follow-up step.
pub fn store_detail(conn: &Connection, batch: &DetailBatch, fetched_at: &str) -> DbResult<()> {
    store_detail_then(conn, batch, fetched_at, |_, _| Ok(()))
}

/// Stores a detail batch in one transaction, then runs `after` inside the
/// same transaction with the batch's PR ids (S14: recompute `pr_derived`
/// there). The whole batch is validated first; an invalid row, an unknown
/// PR, a SQL error or an error from `after` rolls everything back, so no
/// partial batch is ever visible. Never touches `pr_local_state`.
pub fn store_detail_then<F>(
    conn: &Connection,
    batch: &DetailBatch,
    fetched_at: &str,
    after: F,
) -> DbResult<()>
where
    F: FnOnce(&Transaction, &[String]) -> DbResult<()>,
{
    if !is_timestamp(fetched_at) {
        return Err(bad(
            "<batch>",
            "fetched_at",
            "not a YYYY-MM-DDTHH:MM:SSZ timestamp",
        ));
    }
    for d in &batch.prs {
        check_detail(d)?;
    }
    let ids: Vec<String> = batch.prs.iter().map(|d| d.pr_node_id.clone()).collect();
    unique("<batch>", "pr_node_id", ids.iter())?;
    let tx = conn.unchecked_transaction()?;
    for d in &batch.prs {
        write_detail(&tx, d, fetched_at)?;
    }
    after(&tx, &ids)?;
    tx.commit()?;
    Ok(())
}

/// Reads one PR's stored detail back in a stable order (ids within each
/// list; thread comments oldest first). Comment bodies come back as their
/// stored previews. `None` when the PR is not stored.
pub fn load_detail(conn: &Connection, pr: &str) -> DbResult<Option<PrDetail>> {
    let stored: Option<i64> = conn
        .query_row("SELECT 1 FROM pull_request WHERE node_id = ?1", [pr], |r| {
            r.get(0)
        })
        .optional()?;
    if stored.is_none() {
        return Ok(None);
    }
    let reviews = conn
        .prepare(
            "SELECT id, author_login, state, commit_sha, submitted_at
             FROM review WHERE pr_id = ?1 ORDER BY id",
        )?
        .query_map([pr], |r| {
            Ok(ReviewRow {
                id: r.get(0)?,
                author_login: r.get(1)?,
                state: r.get(2)?,
                commit_sha: r.get(3)?,
                submitted_at: r.get(4)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let comments_of = |thread: Option<&str>| -> DbResult<Vec<CommentRow>> {
        let mut st = conn.prepare(
            "SELECT id, author_login, body_preview, url, created_at FROM comment
             WHERE pr_id = ?1 AND thread_id IS ?2
             ORDER BY CASE WHEN ?2 IS NULL THEN id ELSE created_at END, id",
        )?;
        let rows = st.query_map(params![pr, thread], |r| {
            Ok(CommentRow {
                id: r.get(0)?,
                author_login: r.get(1)?,
                body: r.get(2)?,
                url: r.get(3)?,
                created_at: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    };
    let mut threads = conn
        .prepare(
            "SELECT id, path, line, is_resolved, is_outdated,
                    on_old_side, start_line, start_on_old_side
             FROM review_thread WHERE pr_id = ?1 ORDER BY id",
        )?
        .query_map([pr], |r| {
            Ok(ThreadRow {
                id: r.get(0)?,
                path: r.get(1)?,
                line: r.get(2)?,
                is_resolved: r.get(3)?,
                is_outdated: r.get(4)?,
                old_side: r.get(5)?,
                start_line: r.get(6)?,
                start_old_side: r.get(7)?,
                comments: Vec::new(),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for t in &mut threads {
        t.comments = comments_of(Some(&t.id))?;
    }
    let comments = comments_of(None)?;
    let check_runs = conn
        .prepare(
            "SELECT id, head_sha, name, status, conclusion, is_required, details_url,
                    completed_at
             FROM check_run WHERE pr_id = ?1 ORDER BY id",
        )?
        .query_map([pr], |r| {
            Ok(CheckRunRow {
                id: r.get(0)?,
                head_sha: r.get(1)?,
                name: r.get(2)?,
                status: r.get(3)?,
                conclusion: r.get(4)?,
                is_required: r.get(5)?,
                details_url: r.get(6)?,
                completed_at: r.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let events = conn
        .prepare(
            "SELECT id, kind, actor_login, actor_is_bot, occurred_at, head_sha, payload
             FROM pr_event WHERE pr_id = ?1 ORDER BY rowid",
        )?
        .query_map([pr], |r| {
            Ok(EventRow {
                id: r.get(0)?,
                kind: r.get(1)?,
                actor_login: r.get(2)?,
                actor_is_bot: r.get(3)?,
                occurred_at: r.get(4)?,
                head_sha: r.get(5)?,
                payload: r.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(PrDetail {
        pr_node_id: pr.to_string(),
        reviews,
        threads,
        comments,
        check_runs,
        events,
    }))
}

impl Db {
    /// Stores a detail batch through the writer connection, running `after`
    /// (the `pr_derived` recompute) inside the same transaction.
    pub fn store_detail_then<F>(&self, batch: &DetailBatch, after: F) -> DbResult<()>
    where
        F: FnOnce(&Transaction, &[String]) -> DbResult<()>,
    {
        let now = now_iso();
        self.write(|c| store_detail_then(c, batch, &now, after))
    }
}
