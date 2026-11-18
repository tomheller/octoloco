//! One sync run with events and bookkeeping (S9, S2): for every enabled
//! org, sync it (discovery), emit `sync://progress`, record its `sync_state`
//! row; then, in the same run, sync PR detail for what changed
//! (`sync::detail::sync_details`), record the `detail` `sync_state` row and
//! emit one detail `sync://progress` per batch; then record the run's own
//! `sync_state` row and emit `sync://done`. Failed runs are recorded too.
//! Nothing here logs; payloads and stored errors are typed codes, never raw
//! `gh` stderr or tokens.
//!
//! Both phases are awaited inside one [`run_sync`] call, which is the one
//! body the single-flight scheduler runs, so detail sync never runs as a
//! second concurrent sync. Triggering (refresh command, interval, focus) is
//! wired elsewhere (#27).

use std::future::Future;

use rusqlite::Transaction;

use crate::db::writers::now_iso;
use crate::db::{Db, DbError, DbResult};
use crate::events::{EventSink, OrgSyncResult, SyncDone, SyncErrorCode, SyncPhase, SyncProgress};
use crate::gh::client::GhClient;
use crate::gh::error::GhError;
use crate::sync::detail::{DetailRun, DetailSyncError};
use crate::sync::discovery::{EnabledOrg, OrgSyncError, enabled_orgs};

/// `sync_state.scope` of the whole run.
pub const RUN_SCOPE: &str = "sync";

/// `sync_state.scope` of a run's detail phase. Distinct from the per-PR
/// version scopes `detail:<node id>` the sync lane keeps.
pub const DETAIL_SCOPE: &str = "detail";

/// `sync_state.scope` of one org's discovery.
pub fn org_scope(login: &str) -> String {
    format!("discovery:{login}")
}

impl From<&GhError> for SyncErrorCode {
    fn from(e: &GhError) -> Self {
        match e {
            GhError::GhMissing => Self::GhMissing,
            GhError::NotAuthenticated => Self::NotAuthenticated,
            GhError::RateLimited { .. } => Self::RateLimited,
            GhError::Network(_) => Self::Network,
            GhError::GraphQl(_) => Self::GraphQl,
            GhError::Parse(_) => Self::Parse,
            GhError::Forbidden(_) => Self::Forbidden,
        }
    }
}

impl From<&OrgSyncError> for SyncErrorCode {
    fn from(e: &OrgSyncError) -> Self {
        match e {
            OrgSyncError::Gh(g) => Self::from(g),
            OrgSyncError::Db(_) => Self::Database,
            OrgSyncError::MissingNodeId { .. } => Self::MissingNodeId,
        }
    }
}

impl From<&DetailSyncError> for SyncErrorCode {
    fn from(e: &DetailSyncError) -> Self {
        match e {
            DetailSyncError::Gh(g) => Self::from(g),
            DetailSyncError::Db(_) => Self::Database,
        }
    }
}

/// Syncs one org and returns how many PRs were stored. Injected so tests
/// need neither gh nor network.
pub trait OrgSyncer {
    fn sync_org(
        &self,
        db: &Db,
        org: &EnabledOrg,
    ) -> impl Future<Output = Result<usize, OrgSyncError>>;
}

/// The real syncer: the sync lane's discovery for one org over a gh client.
/// It is exactly [`crate::sync::discovery::sync_org`]; the app lane keeps no
/// copy of its steps.
pub struct GhOrgSyncer<C: GhClient>(pub C);

impl<C: GhClient> OrgSyncer for GhOrgSyncer<C> {
    async fn sync_org(&self, db: &Db, org: &EnabledOrg) -> Result<usize, OrgSyncError> {
        crate::sync::discovery::sync_org(&self.0, db, org).await
    }
}

/// Syncs PR detail for the stored PRs that changed since their detail was
/// last stored. Injected so tests need neither gh nor network. `now` is the
/// `YYYY-MM-DDTHH:MM:SSZ` time stamped on stored rows.
pub trait DetailSyncer {
    fn sync_details(&self, db: &Db, now: &str) -> impl Future<Output = Result<DetailRun, DbError>>;
}

/// The `pr_derived` recompute hook handed to `sync_details`. Placeholder:
/// a no-op until the later inbox item that owns the `pr_derived` recompute
/// lands and replaces it here.
fn recompute_placeholder(_tx: &Transaction, _prs: &[String]) -> DbResult<()> {
    Ok(())
}

/// The real detail syncer: exactly the sync lane's
/// [`crate::sync::detail::sync_details`] over a gh client, with no opened
/// PRs (opening a PR is wired by a later item) and the recompute
/// placeholder.
pub struct GhDetailSyncer<C: GhClient>(pub C);

impl<C: GhClient> DetailSyncer for GhDetailSyncer<C> {
    async fn sync_details(&self, db: &Db, now: &str) -> Result<DetailRun, DbError> {
        crate::sync::detail::sync_details(&self.0, db, &[], now, recompute_placeholder).await
    }
}

/// Upserts one `sync_state` row through the db lane's allow-listed
/// [`Db::record_sync_run`]: only the typed code's text is ever stored.
/// `last_started` is always set; on success `last_success` is set and
/// `last_error` cleared; on failure `last_error` is the code and the
/// previous `last_success` is kept.
pub fn record_sync_state(
    db: &Db,
    scope: &str,
    started: &str,
    finished: &str,
    error: Option<SyncErrorCode>,
) -> DbResult<()> {
    db.record_sync_run(scope, started, finished, error.map(SyncErrorCode::as_str))
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// What the detail phase did, for `sync://done`.
struct DetailOutcome {
    prs: u32,
    error: Option<SyncErrorCode>,
}

/// The detail phase: runs `detail` once, records the [`DETAIL_SCOPE`]
/// `sync_state` row (an error code only), then emits one detail
/// `sync://progress` per batch. A failure here never touches what
/// discovery stored. Returns the phase outcome and whether bookkeeping
/// failed.
async fn run_detail_phase<D, E, N>(db: &Db, detail: &D, sink: &E, now: &N) -> (DetailOutcome, bool)
where
    D: DetailSyncer,
    E: EventSink,
    N: Fn() -> String,
{
    let started = now();
    let run = detail.sync_details(db, &started).await;
    let error = match &run {
        Err(_) => Some(SyncErrorCode::Database),
        Ok(r) => r
            .batches
            .iter()
            .find_map(|b| b.result.as_ref().err().map(SyncErrorCode::from)),
    };
    let bookkeeping_failed = record_sync_state(db, DETAIL_SCOPE, &started, &now(), error).is_err();
    let mut prs = 0;
    if let Ok(r) = &run {
        let total = count(r.batches.len());
        let mut failed = 0;
        for (i, b) in r.batches.iter().enumerate() {
            let (stored, err) = match &b.result {
                Ok(n) => (count(*n), None),
                Err(e) => (0, Some(SyncErrorCode::from(e))),
            };
            if err.is_some() {
                failed += 1;
            }
            prs += stored;
            sink.emit(&SyncProgress {
                phase: SyncPhase::Detail,
                org: String::new(),
                done: count(i + 1),
                total,
                prs: stored,
                failed,
                error: err,
            });
        }
    }
    (DetailOutcome { prs, error }, bookkeeping_failed)
}

/// Runs one sync with timestamps from `now`: discovery over every enabled
/// org, then the detail phase, both inside this one call. Emits one
/// discovery `sync://progress` per org, one detail `sync://progress` per
/// detail batch, then exactly one `sync://done`, after `sync_state` is
/// written. Returns the `sync://done` payload.
pub async fn run_sync_with<S, D, E, N>(
    db: &Db,
    syncer: &S,
    detail: &D,
    sink: &E,
    now: N,
) -> SyncDone
where
    S: OrgSyncer,
    D: DetailSyncer,
    E: EventSink,
    N: Fn() -> String,
{
    let started_at = now();
    let mut results = Vec::new();
    let mut run_error = None;

    match enabled_orgs(db) {
        Err(_) => run_error = Some(SyncErrorCode::Database),
        Ok(orgs) => {
            let total = count(orgs.len());
            let mut failed = 0;
            for (i, org) in orgs.iter().enumerate() {
                let org_started = now();
                let (prs, error) = match syncer.sync_org(db, org).await {
                    Ok(n) => (count(n), None),
                    Err(e) => (0, Some(SyncErrorCode::from(&e))),
                };
                if error.is_some() {
                    failed += 1;
                }
                if record_sync_state(db, &org_scope(&org.login), &org_started, &now(), error)
                    .is_err()
                {
                    run_error = Some(SyncErrorCode::Database);
                }
                sink.emit(&SyncProgress {
                    phase: SyncPhase::Discovery,
                    org: org.login.clone(),
                    done: count(i + 1),
                    total,
                    prs,
                    failed,
                    error,
                });
                results.push(OrgSyncResult {
                    org: org.login.clone(),
                    ok: error.is_none(),
                    prs,
                    error,
                });
            }
        }
    }

    // Detail runs after discovery, awaited in this same run (never spawned),
    // so the scheduler's single-flight guard covers both phases.
    let (detail_out, detail_bookkeeping_failed) = run_detail_phase(db, detail, sink, &now).await;
    if detail_bookkeeping_failed {
        run_error = Some(SyncErrorCode::Database);
    }

    let finished_at = now();
    let first_org_error = results.iter().find_map(|r| r.error);
    let stored_error = run_error.or(first_org_error).or(detail_out.error);
    if record_sync_state(db, RUN_SCOPE, &started_at, &finished_at, stored_error).is_err() {
        run_error = Some(SyncErrorCode::Database);
    }
    let done = SyncDone {
        ok: run_error.is_none() && first_org_error.is_none() && detail_out.error.is_none(),
        started_at,
        finished_at,
        error: run_error,
        orgs: results,
        detail_prs: detail_out.prs,
        detail_error: detail_out.error,
    };
    sink.emit(&done);
    done
}

/// [`run_sync_with`] on the wall clock.
pub async fn run_sync<S: OrgSyncer, D: DetailSyncer, E: EventSink>(
    db: &Db,
    syncer: &S,
    detail: &D,
    sink: &E,
) -> SyncDone {
    run_sync_with(db, syncer, detail, sink, now_iso).await
}

/// The bookkeeping columns of one `sync_state` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncStateRow {
    pub last_started: Option<String>,
    pub last_success: Option<String>,
    pub last_error: Option<String>,
}

/// Reads one `sync_state` row, if the scope has one.
pub fn read_sync_state(db: &Db, scope: &str) -> DbResult<Option<SyncStateRow>> {
    db.read(|c| {
        match c.query_row(
            "SELECT last_started, last_success, last_error FROM sync_state WHERE scope = ?1",
            [scope],
            |r| {
                Ok(SyncStateRow {
                    last_started: r.get(0)?,
                    last_success: r.get(1)?,
                    last_error: r.get(2)?,
                })
            },
        ) {
            Ok(row) => Ok(Some(row)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(DbError::from(e)),
        }
    })
}

/// Test double: a detail phase with nothing to fetch (no batches).
#[cfg(test)]
pub(crate) struct NoDetail;

#[cfg(test)]
impl DetailSyncer for NoDetail {
    async fn sync_details(&self, _db: &Db, _now: &str) -> Result<DetailRun, DbError> {
        Ok(DetailRun::default())
    }
}

#[cfg(test)]
#[path = "sync_tests.rs"]
mod sync_tests;

#[cfg(test)]
#[path = "sync_org_call_tests.rs"]
mod sync_org_call_tests;

#[cfg(test)]
#[path = "sync_detail_tests.rs"]
mod sync_detail_tests;
