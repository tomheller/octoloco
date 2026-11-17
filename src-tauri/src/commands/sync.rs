//! One sync run with events and bookkeeping (S9): for every enabled org,
//! sync it, emit `sync://progress`, record its `sync_state` row; then record
//! the run's own `sync_state` row and emit `sync://done`. Failed runs are
//! recorded too. Nothing here logs; payloads and stored errors are typed
//! codes, never raw `gh` stderr or tokens.
//!
//! Triggering (refresh command, interval, focus) is wired elsewhere (#27).

use std::future::Future;

use rusqlite::params;

use crate::db::writers::now_iso;
use crate::db::{Db, DbError, DbResult};
use crate::events::{EventSink, OrgSyncResult, SyncDone, SyncErrorCode, SyncProgress};
use crate::gh::client::GhClient;
use crate::gh::error::GhError;
use crate::sync::discovery::{EnabledOrg, OrgSyncError, enabled_orgs};

/// `sync_state.scope` of the whole run.
pub const RUN_SCOPE: &str = "sync";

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

/// Upserts one `sync_state` row. `last_started` is always set; on success
/// `last_success` is set and `last_error` cleared; on failure `last_error`
/// is the code and the previous `last_success` is kept.
pub fn record_sync_state(
    db: &Db,
    scope: &str,
    started: &str,
    finished: &str,
    error: Option<SyncErrorCode>,
) -> DbResult<()> {
    let success = error.is_none().then_some(finished);
    let err = error.map(SyncErrorCode::as_str);
    db.write(|c| {
        c.execute(
            "INSERT INTO sync_state (scope, last_started, last_success, last_error)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(scope) DO UPDATE SET
               last_started = excluded.last_started,
               last_success = COALESCE(excluded.last_success, sync_state.last_success),
               last_error   = excluded.last_error",
            params![scope, started, success, err],
        )?;
        Ok(())
    })
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Runs one sync over every enabled org with timestamps from `now`.
/// Emits one `sync://progress` per org, then exactly one `sync://done`,
/// after `sync_state` is written. Returns the `sync://done` payload.
pub async fn run_sync_with<S, E, N>(db: &Db, syncer: &S, sink: &E, now: N) -> SyncDone
where
    S: OrgSyncer,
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

    let finished_at = now();
    let first_org_error = results.iter().find_map(|r| r.error);
    let stored_error = run_error.or(first_org_error);
    if record_sync_state(db, RUN_SCOPE, &started_at, &finished_at, stored_error).is_err() {
        run_error = Some(SyncErrorCode::Database);
    }
    let done = SyncDone {
        ok: run_error.is_none() && first_org_error.is_none(),
        started_at,
        finished_at,
        error: run_error,
        orgs: results,
    };
    sink.emit(&done);
    done
}

/// [`run_sync_with`] on the wall clock.
pub async fn run_sync<S: OrgSyncer, E: EventSink>(db: &Db, syncer: &S, sink: &E) -> SyncDone {
    run_sync_with(db, syncer, sink, now_iso).await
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

#[cfg(test)]
#[path = "sync_tests.rs"]
mod sync_tests;

#[cfg(test)]
#[path = "sync_org_call_tests.rs"]
mod sync_org_call_tests;
