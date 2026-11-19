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
//! * Fetch: `gh::detail::fetch_batch` (one aliased query by node id), at
//!   most [`MAX_BATCH`] PRs per query. Ids failing `node_id_ok` are skipped
//!   and reported, never sent.
//! * State: read from the fetched timeline (`closure_of`): a MERGED event
//!   means MERGED; otherwise the last CLOSED / REOPENED event decides
//!   CLOSED or still OPEN.
//! * Transactions: each batch is stored with `store_detail_then` in one
//!   transaction whose after-hook writes the new state, the detail versions,
//!   the sweep markers and the caller's `pr_derived` recompute. A failing
//!   batch (gh or DB) rolls back only itself; the other batches are still
//!   fetched and stored, and its PRs stay selected for the next sweep.
//! * `pr_local_state` is never read or written; `pull_request` rows are
//!   only updated in place (state, `merged_at`, `closed_at`,
//!   `remote_updated_at`), never inserted, replaced or deleted.
//!
//! Read-only against GitHub (only `GhClient::graphql` detail queries), no
//! shell strings, and nothing here logs.

use rusqlite::{Connection, Transaction, params};

use super::detail::{DetailSyncError, record_versions, to_rows};
use crate::db::detail::{DetailBatch, store_detail_then};
use crate::db::{Db, DbError, DbResult};
use crate::gh::client::GhClient;
use crate::gh::detail::{EventKind, MAX_BATCH, PrDetail, fetch_batch, node_id_ok};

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

/// What a fetched PR's timeline says about its state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Closure {
    Merged {
        at: String,
    },
    Closed {
        at: String,
    },
    /// Still open on GitHub: the user lost involvement (or search lags).
    Open,
}

/// A merge is terminal, so any MERGED event means merged. Otherwise the
/// last CLOSED or REOPENED event (timeline order) decides.
pub fn closure_of(p: &PrDetail) -> Closure {
    if let Some(m) = p.events.iter().find(|e| e.kind == EventKind::Merged) {
        return Closure::Merged {
            at: m.occurred_at.clone(),
        };
    }
    match p
        .events
        .iter()
        .rev()
        .find(|e| matches!(e.kind, EventKind::Closed | EventKind::Reopened))
    {
        Some(e) if e.kind == EventKind::Closed => Closure::Closed {
            at: e.occurred_at.clone(),
        },
        _ => Closure::Open,
    }
}

/// One PR selected for the sweep, with the `last_started` of the discovery
/// run it was found absent from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Absent {
    pub node_id: String,
    pub discovery_started: String,
}

/// The OPEN PRs absent from their org's latest successful discovery and
/// not yet swept against it, most recently updated first.
pub fn absent_open_prs(conn: &Connection) -> DbResult<Vec<Absent>> {
    let mut stmt = conn.prepare(
        "SELECT pr.node_id, d.last_started FROM pull_request pr
         JOIN repo r ON r.id = pr.repo_id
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
        }
        t
    }
}

/// Writes one PR's state and its sweep marker. Runs inside the batch's
/// transaction. Only a row still OPEN changes state.
fn mark(
    tx: &Transaction,
    p: &PrDetail,
    c: &Closure,
    swept_against: &str,
    now: &str,
) -> DbResult<()> {
    match c {
        Closure::Merged { at } => tx.execute(
            "UPDATE pull_request SET state = 'MERGED', merged_at = ?2,
                 closed_at = COALESCE(closed_at, ?2), remote_updated_at = ?3
             WHERE node_id = ?1 AND state = 'OPEN'",
            params![p.node_id, at, p.updated_at],
        )?,
        Closure::Closed { at } => tx.execute(
            "UPDATE pull_request SET state = 'CLOSED', closed_at = ?2, remote_updated_at = ?3
             WHERE node_id = ?1 AND state = 'OPEN'",
            params![p.node_id, at, p.updated_at],
        )?,
        Closure::Open => tx.execute(
            "UPDATE pull_request SET remote_updated_at = ?2 WHERE node_id = ?1",
            params![p.node_id, p.updated_at],
        )?,
    };
    tx.execute(
        "INSERT INTO sync_state (scope, last_started, last_success, last_error, cursor)
         VALUES (?1, ?2, ?2, NULL, ?3)
         ON CONFLICT(scope) DO UPDATE SET
           last_started = excluded.last_started, last_success = excluded.last_success,
           last_error = NULL, cursor = excluded.cursor",
        params![sweep_scope(&p.node_id), now, swept_against],
    )?;
    Ok(())
}

/// Fetches one batch by node id and stores it in one transaction: detail
/// rows, then state, sweep markers, detail versions and `recompute`.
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
    let fetched = fetch_batch(c, &refs).await?;
    let closures: Vec<Closure> = fetched.iter().map(closure_of).collect();
    let rows = DetailBatch {
        prs: fetched.iter().map(to_rows).collect(),
    };
    db.write(|conn| {
        store_detail_then(conn, &rows, now, |tx, stored| {
            // fetch_batch returns PRs in request order (it checks each id).
            for ((p, c), a) in fetched.iter().zip(&closures).zip(batch) {
                mark(tx, p, c, &a.discovery_started, now)?;
            }
            record_versions(tx, &fetched, now)?;
            recompute(tx, stored)
        })
    })?;
    let mut s = Swept::default();
    for c in &closures {
        match c {
            Closure::Merged { .. } => s.merged += 1,
            Closure::Closed { .. } => s.closed += 1,
            Closure::Open => s.still_open += 1,
        }
    }
    Ok(s)
}

/// Runs one closure sweep: selects the absent OPEN PRs
/// ([`absent_open_prs`]), fetches them in batches of at most [`MAX_BATCH`]
/// and stores each batch in its own transaction, calling `recompute` (the
/// `pr_derived` recompute) inside it with the batch's PR ids. A failed
/// batch is reported in its outcome and the loop moves on; its PRs get no
/// sweep marker, so the next sweep selects them again. `now` is the
/// `YYYY-MM-DDTHH:MM:SSZ` time stamped on stored rows.
///
/// Errs only if the selection itself cannot be read.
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
    let selected = db.read(absent_open_prs)?;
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
    Ok(run)
}
