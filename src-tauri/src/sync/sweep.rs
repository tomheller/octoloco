//! Closure sweep (S4, Tier 3): PRs stored as OPEN but absent from their
//! org's latest discovery are fetched by node id to learn whether they were
//! merged, closed, or are still open (the user lost involvement), and their
//! state is updated.
//!
//! * Selection: a PR is swept when it is `OPEN` in the DB, its repo's org
//!   is enabled, that org's latest discovery (`sync_state` scope
//!   `discovery:<login>`) succeeded (`last_error` is NULL), and the PR was
//!   not written by that run (`summary_fetched_at < last_started`). A PR
//!   already swept against that same discovery run (its `sweep:<node id>`
//!   row's `cursor` equals the run's `last_started`) is not selected again,
//!   so an unchanged world makes no gh call. Orgs never discovered, or whose
//!   latest discovery failed, are not swept: absence there means nothing.
//! * Ignored and archived repos (#62): PRs in a repo with `is_ignored = 1`
//!   (the user's mute; docs/sync-design.md: "excluded client-side") or
//!   `is_archived = 1` are never selected, so never fetched, matching the
//!   inbox query (`inbox::query`, which hides both). Archived repos are
//!   read-only on GitHub, so their PRs cannot be merged or closed there
//!   while archived; asking would spend budget for nothing the inbox shows.
//!   The filter is by repo id, never by name. Markers already written stay
//!   as they are; once the repo is un-ignored (or un-archived) its PRs are
//!   selected by the next sweep that finds them absent from a discovery run
//!   they were not yet checked against.
//! * Fetch: `gh::closure::fetch_closures` (#60: one aliased by-id query
//!   asking `state`, `merged`, `mergedAt`, `closedAt`), at most
//!   [`MAX_BATCH`] PRs per query, through `GhClient::graphql_partial`. Ids
//!   failing `node_id_ok` are skipped and reported, never sent.
//! * State: taken directly from `Closure::Found`: MERGED (with its
//!   `mergedAt` and `closedAt`), CLOSED (with `closedAt`) or still OPEN.
//!   Only a row still `OPEN` in the DB changes state.
//! * Unverifiable PRs: `NotFound` (deleted, or hidden: GitHub answers
//!   FORBIDDEN, e.g. for a repo behind org SAML/SSO enforcement, and #60
//!   reads that as `NotFound`) and `NotPullRequest` never close or merge a
//!   PR. It stays OPEN and its `sweep:<node id>` marker records only an
//!   error code ([`UNVERIFIABLE_NOT_FOUND`] / [`UNVERIFIABLE_NOT_PR`],
//!   never gh text) in `last_error`, keeping its previous `last_success`.
//!   Retry policy: the marker's `cursor` is still set to the discovery run
//!   it was checked against, exactly like a still-open PR, so it is asked
//!   again once per later discovery run that again misses it, never on
//!   every sweep (no hot loop for a permanently hidden PR). Its batch-mates
//!   are stored normally.
//! * Transactions: each batch is written through `store_detail_then` (with
//!   no detail rows: the closure query fetches none, so discovery and
//!   detail data are untouched) in one transaction whose after-hook writes
//!   the new states, the sweep markers and the caller's `pr_derived`
//!   recompute (with the batch's found PR ids). A failing batch (gh or DB)
//!   rolls back only itself; the other batches are still fetched and
//!   stored, and its PRs get no marker, so the next sweep selects them
//!   again.
//! * Batch errors: when any batch was sent, the run-level row
//!   [`SWEEP_RUN_SCOPE`] records the first failing batch's error code
//!   (`SyncErrorCode`, never gh text), or success when none failed.
//! * `pr_local_state` is never read or written; `pull_request` rows are
//!   only updated in place (state, `merged_at`, `closed_at`), never
//!   inserted, replaced or deleted. `remote_updated_at` is left alone: the
//!   closure query does not return `updatedAt`, and that column is the
//!   detail sync's version key.
//!
//! Read-only against GitHub (only the by-id closure query), no shell
//! strings, and nothing here logs.

use rusqlite::{Connection, Transaction, params};

use super::detail::DetailSyncError;
use crate::db::detail::{DetailBatch, store_detail_then};
use crate::db::sync_state::is_error_code;
use crate::db::{Db, DbError, DbResult};
use crate::events::SyncErrorCode;
use crate::gh::client::GhClient;
use crate::gh::closure::{Closure, NodeClosure, PrState, fetch_closures};
use crate::gh::detail::{MAX_BATCH, node_id_ok};

/// `sync_state` scope prefix of one org's discovery run. Must equal the
/// app lane's `commands::sync::org_scope` (pinned by a test).
pub const DISCOVERY_SCOPE_PREFIX: &str = "discovery:";

/// `sync_state` scope prefix of a PR's sweep marker.
pub const SWEEP_SCOPE_PREFIX: &str = "sweep:";

/// The `sync_state` scope of `login`'s discovery run.
pub fn discovery_scope(login: &str) -> String {
    format!("{DISCOVERY_SCOPE_PREFIX}{login}")
}

/// The `sync_state` scope of `pr`'s sweep marker.
pub fn sweep_scope(pr: &str) -> String {
    format!("{SWEEP_SCOPE_PREFIX}{pr}")
}

/// `sync_state` scope of the sweep run as a whole (batch-level errors).
/// Distinct from the per-PR `sweep:<node id>` markers.
pub const SWEEP_RUN_SCOPE: &str = "sweep";

/// Marker error code: the by-id query returned no node (deleted, or hidden
/// from the viewer: FORBIDDEN / SAML-SSO reads as not found).
pub const UNVERIFIABLE_NOT_FOUND: &str = "NotFound";

/// Marker error code: the id resolved to a node that is not a PullRequest.
pub const UNVERIFIABLE_NOT_PR: &str = "NotPullRequest";

/// The error code stored for a failed batch: a typed code, never gh text.
pub fn batch_error_code(e: &DetailSyncError) -> SyncErrorCode {
    match e {
        DetailSyncError::Gh(g) => SyncErrorCode::from(g),
        DetailSyncError::Db(_) => SyncErrorCode::Database,
    }
}

/// One PR selected for the sweep, with the `last_started` of the discovery
/// run it was found absent from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Absent {
    pub node_id: String,
    pub discovery_started: String,
}

/// The OPEN PRs, in repos neither ignored nor archived, absent from their
/// org's latest successful discovery and not yet swept against it, most
/// recently updated first.
pub fn absent_open_prs(conn: &Connection) -> DbResult<Vec<Absent>> {
    let mut stmt = conn.prepare(
        "SELECT pr.node_id, d.last_started FROM pull_request pr
         JOIN repo r ON r.id = pr.repo_id AND r.is_ignored = 0 AND r.is_archived = 0
         JOIN org o ON o.id = r.org_id AND o.enabled = 1
         JOIN sync_state d ON d.scope = ?1 || o.login
         LEFT JOIN sync_state w ON w.scope = ?2 || pr.node_id
         WHERE pr.state = 'OPEN'
           AND d.last_error IS NULL
           AND d.last_success IS NOT NULL
           AND d.last_started IS NOT NULL
           AND pr.summary_fetched_at < d.last_started
           AND w.cursor IS NOT d.last_started
         ORDER BY pr.remote_updated_at DESC, pr.node_id",
    )?;
    let rows = stmt.query_map([DISCOVERY_SCOPE_PREFIX, SWEEP_SCOPE_PREFIX], |r| {
        Ok(Absent {
            node_id: r.get(0)?,
            discovery_started: r.get(1)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

/// How one batch's PRs turned out.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Swept {
    pub merged: usize,
    pub closed: usize,
    pub still_open: usize,
    /// `NotFound` / `NotPullRequest`: left OPEN, marker records the code.
    pub unverifiable: usize,
}

/// One batch's result: the PR ids it held and what was stored.
#[derive(Debug)]
pub struct SweepBatch {
    pub ids: Vec<String>,
    pub result: Result<Swept, DetailSyncError>,
}

/// What one sweep did.
#[derive(Debug, Default)]
pub struct SweepRun {
    /// Every batch sent, in order; none holds more than [`MAX_BATCH`] ids.
    pub batches: Vec<SweepBatch>,
    /// Selected PRs whose node id fails `gh::detail::node_id_ok`; never sent.
    pub skipped: Vec<String>,
}

impl SweepRun {
    /// Totals over the batches that were stored.
    pub fn swept(&self) -> Swept {
        let mut t = Swept::default();
        for s in self.batches.iter().filter_map(|b| b.result.as_ref().ok()) {
            t.merged += s.merged;
            t.closed += s.closed;
            t.still_open += s.still_open;
            t.unverifiable += s.unverifiable;
        }
        t
    }
}

/// Writes one PR's sweep marker: checked against `swept_against`, with
/// `error` (an allow-listed code) when its state could not be verified.
/// An unverifiable marker keeps the previous `last_success`.
fn write_marker(
    tx: &Transaction,
    pr: &str,
    swept_against: &str,
    now: &str,
    error: Option<&str>,
) -> DbResult<()> {
    if let Some(code) = error.filter(|c| !is_error_code(c)) {
        return Err(DbError::InvalidSyncErrorCode(
            code.chars().take(64).collect(),
        ));
    }
    let success = error.is_none().then_some(now);
    tx.execute(
        "INSERT INTO sync_state (scope, last_started, last_success, last_error, cursor)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(scope) DO UPDATE SET
           last_started = excluded.last_started,
           last_success = COALESCE(excluded.last_success, sync_state.last_success),
           last_error = excluded.last_error, cursor = excluded.cursor",
        params![sweep_scope(pr), now, success, error, swept_against],
    )?;
    Ok(())
}

/// Writes one PR's state (only a row still OPEN changes, and only for a
/// found MERGED / CLOSED PR) and its sweep marker. Runs inside the batch's
/// transaction. Returns whether the PR was found (its row may change).
fn mark(tx: &Transaction, n: &NodeClosure, swept_against: &str, now: &str) -> DbResult<bool> {
    let error = match &n.closure {
        Closure::Found {
            state: PrState::Merged,
            merged_at,
            closed_at,
        } => {
            tx.execute(
                "UPDATE pull_request SET state = 'MERGED', merged_at = ?2,
                     closed_at = COALESCE(?3, ?2)
                 WHERE node_id = ?1 AND state = 'OPEN'",
                params![n.node_id, merged_at, closed_at],
            )?;
            None
        }
        Closure::Found {
            state: PrState::Closed,
            closed_at,
            ..
        } => {
            tx.execute(
                "UPDATE pull_request SET state = 'CLOSED', closed_at = ?2
                 WHERE node_id = ?1 AND state = 'OPEN'",
                params![n.node_id, closed_at],
            )?;
            None
        }
        Closure::Found {
            state: PrState::Open,
            ..
        } => None,
        Closure::NotFound => Some(UNVERIFIABLE_NOT_FOUND),
        Closure::NotPullRequest { .. } => Some(UNVERIFIABLE_NOT_PR),
    };
    write_marker(tx, &n.node_id, swept_against, now, error)?;
    Ok(error.is_none())
}

/// Fetches one batch's closure state by node id and stores it in one
/// transaction: states, sweep markers, then `recompute` with the found ids.
async fn sweep_batch<C, R>(
    c: &C,
    db: &Db,
    batch: &[Absent],
    now: &str,
    recompute: &R,
) -> Result<Swept, DetailSyncError>
where
    C: GhClient,
    R: Fn(&Transaction, &[String]) -> DbResult<()>,
{
    let refs: Vec<&str> = batch.iter().map(|a| a.node_id.as_str()).collect();
    let fetched = fetch_closures(c, &refs).await?;
    // fetch_closures answers one NodeClosure per id, in request order.
    if fetched.len() != batch.len()
        || fetched
            .iter()
            .zip(batch)
            .any(|(n, a)| n.node_id != a.node_id)
    {
        return Err(DetailSyncError::Gh(crate::gh::error::GhError::Parse(
            "closure answers do not match the batch".into(),
        )));
    }
    db.write(|conn| {
        store_detail_then(conn, &DetailBatch { prs: Vec::new() }, now, |tx, _| {
            let mut found = Vec::new();
            for (n, a) in fetched.iter().zip(batch) {
                if mark(tx, n, &a.discovery_started, now)? {
                    found.push(n.node_id.clone());
                }
            }
            recompute(tx, &found)
        })
    })?;
    let mut s = Swept::default();
    for n in &fetched {
        match &n.closure {
            Closure::Found { state, .. } => match state {
                PrState::Merged => s.merged += 1,
                PrState::Closed => s.closed += 1,
                PrState::Open => s.still_open += 1,
            },
            Closure::NotFound | Closure::NotPullRequest { .. } => s.unverifiable += 1,
        }
    }
    Ok(s)
}

/// Runs one closure sweep: selects the absent OPEN PRs
/// ([`absent_open_prs`]), fetches them in batches of at most [`MAX_BATCH`]
/// and stores each batch in its own transaction, calling `recompute` (the
/// `pr_derived` recompute) inside it with the batch's PR ids. A failed
/// batch is reported in its outcome and the loop moves on; its PRs get no
/// sweep marker, so the next sweep selects them again. When any batch was
/// sent, [`SWEEP_RUN_SCOPE`] records the first failure's code (or success).
/// `now` is the `YYYY-MM-DDTHH:MM:SSZ` time stamped on stored rows.
///
/// Errs only if the selection itself cannot be read or the run row cannot
/// be written.
pub async fn sweep_closures<C, R>(
    c: &C,
    db: &Db,
    now: &str,
    recompute: R,
) -> Result<SweepRun, DbError>
where
    C: GhClient,
    R: Fn(&Transaction, &[String]) -> DbResult<()>,
{
    sweep_closures_scoped(c, db, now, recompute, super::scope::Scope::All).await
}

/// [`sweep_closures`] for the PRs one account owns (see `sync::scope`).
pub async fn sweep_closures_scoped<C, R>(
    c: &C,
    db: &Db,
    now: &str,
    recompute: R,
    scope: super::scope::Scope,
) -> Result<SweepRun, DbError>
where
    C: GhClient,
    R: Fn(&Transaction, &[String]) -> DbResult<()>,
{
    let selected = db.read(|conn| {
        let mut all = absent_open_prs(conn)?;
        let mut keep = Vec::new();
        for a in all.drain(..) {
            if super::scope::covers(conn, scope, &a.node_id)? {
                keep.push(a);
            }
        }
        Ok(keep)
    })?;
    let (ok, skipped): (Vec<Absent>, Vec<Absent>) =
        selected.into_iter().partition(|a| node_id_ok(&a.node_id));
    let mut run = SweepRun {
        batches: Vec::new(),
        skipped: skipped.into_iter().map(|a| a.node_id).collect(),
    };
    for chunk in ok.chunks(MAX_BATCH) {
        let result = sweep_batch(c, db, chunk, now, &recompute).await;
        run.batches.push(SweepBatch {
            ids: chunk.iter().map(|a| a.node_id.clone()).collect(),
            result,
        });
    }
    if !run.batches.is_empty() {
        let code = run
            .batches
            .iter()
            .find_map(|b| b.result.as_ref().err())
            .map(|e| batch_error_code(e).as_str());
        db.record_sync_run(SWEEP_RUN_SCOPE, now, now, code)?;
    }
    Ok(run)
}
