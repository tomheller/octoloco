//! Runs each sync step as the account that owns the data. Accounts that are
//! not enabled extras use the primary client (gh's active account, as
//! before); each enabled extra gets a client carrying its own token, read
//! fresh for the call and kept in memory only.

use crate::commands::sync::{DetailSyncer, OrgSyncer, SweepSyncer};
use crate::db::{Db, DbError};
use crate::gh::{
    accounts::{AccountGhClient, fetch_token},
    client::{GhClient, RealGhClient},
    error::GhError,
    orgs::OrgsClient,
};
use crate::sync::{
    detail::{BatchOutcome, DetailRun, DetailSyncError, sync_details_scoped},
    discovery::{EnabledOrg, OrgSyncError},
    scope::Scope,
    sweep::{SweepBatch, SweepRun, sweep_closures_scoped},
};
use serde_json::Value;
use std::future::Future;

/// Where clients come from. The app uses [`SystemClients`]; tests inject
/// fakes that record which account made each call.
pub trait ClientSource {
    type Client: GhClient;
    /// The client for accounts that are not enabled extras.
    fn primary(&self) -> Self::Client;
    /// The client for an enabled extra account.
    fn for_account(&self, login: &str) -> impl Future<Output = Result<Self::Client, GhError>>;
}

/// The primary (process environment) client, or one account's.
pub enum AnyGh {
    Primary,
    Account(AccountGhClient),
}

impl GhClient for AnyGh {
    async fn auth_status(&self) -> Result<String, GhError> {
        match self {
            Self::Primary => RealGhClient.auth_status().await,
            Self::Account(c) => c.auth_status().await,
        }
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        match self {
            Self::Primary => RealGhClient.viewer().await,
            Self::Account(c) => c.viewer().await,
        }
    }
    async fn graphql(&self, q: &str, v: &[(&str, &str)]) -> Result<Value, GhError> {
        match self {
            Self::Primary => RealGhClient.graphql(q, v).await,
            Self::Account(c) => c.graphql(q, v).await,
        }
    }
    async fn graphql_partial(&self, q: &str, v: &[(&str, &str)]) -> Result<Value, GhError> {
        match self {
            Self::Primary => RealGhClient.graphql_partial(q, v).await,
            Self::Account(c) => c.graphql_partial(q, v).await,
        }
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        match self {
            Self::Primary => RealGhClient.rate_limit().await,
            Self::Account(c) => c.rate_limit().await,
        }
    }
    async fn my_teams(&self, page: u32) -> Result<Value, GhError> {
        match self {
            Self::Primary => RealGhClient.my_teams(page).await,
            Self::Account(c) => c.my_teams(page).await,
        }
    }
}

impl OrgsClient for AnyGh {
    async fn viewer_orgs_page(&self, page: u32) -> Result<Value, GhError> {
        match self {
            Self::Primary => RealGhClient.viewer_orgs_page(page).await,
            Self::Account(c) => c.viewer_orgs_page(page).await,
        }
    }
}

/// The real source: gh's own environment, and `gh auth token` per account.
#[derive(Clone, Copy, Default)]
pub struct SystemClients;

impl ClientSource for SystemClients {
    type Client = AnyGh;
    fn primary(&self) -> AnyGh {
        AnyGh::Primary
    }
    async fn for_account(&self, login: &str) -> Result<AnyGh, GhError> {
        Ok(AnyGh::Account(AccountGhClient::new(
            fetch_token(login).await?,
        )))
    }
}

/// Syncs, fetches detail and sweeps as the right account.
#[derive(Clone, Copy, Default)]
pub struct Routed<S: ClientSource>(pub S);

/// The login gh is active as, when it can be read. `None` (gh failed or the
/// text has no account) means "unknown", and callers then keep the old
/// behaviour rather than block every sync.
pub async fn active_login<S: ClientSource>(src: &S) -> Option<String> {
    let text = src.primary().auth_status().await.ok()?;
    crate::gh::accounts::parse_accounts(&text)
        .into_iter()
        .find(|a| a.active)
        .map(|a| a.login)
}

/// The scope the primary client may fetch: PRs of the active account only
/// when it is known (so a `gh auth switch` outside the app never makes the
/// old account's data be fetched with the new account's credentials), else
/// every PR of a non-extra account as before.
fn primary_scope(db: &Db, active: Option<&str>) -> Result<Scope, DbError> {
    let Some(login) = active else {
        return Ok(Scope::Primary);
    };
    let id = db
        .list_accounts()?
        .into_iter()
        .find(|a| a.login.eq_ignore_ascii_case(login))
        .map_or(-1, |a| a.id);
    Ok(Scope::ActiveOnly(id))
}

/// True when an org of a non-extra account may be read with the primary
/// client: the active account is unknown, or it is this org's account.
pub fn primary_may_serve(active: Option<&str>, account_login: &str) -> bool {
    active.is_none_or(|a| a.eq_ignore_ascii_case(account_login))
}

/// The enabled extra accounts: `(account id, login)`.
fn extras(db: &Db) -> Result<Vec<(i64, String)>, DbError> {
    Ok(db
        .list_accounts()?
        .into_iter()
        .filter(|a| a.enabled)
        .map(|a| (a.id, a.login))
        .collect())
}

impl<S: ClientSource> OrgSyncer for Routed<S> {
    async fn sync_org(&self, db: &Db, org: &EnabledOrg) -> Result<usize, OrgSyncError> {
        match db.org_account(org.id)? {
            Some((_, login, true)) => {
                let c = self.0.for_account(&login).await?;
                crate::sync::discovery::sync_org(&c, db, org).await
            }
            Some((_, login, false)) => {
                // Not an enabled extra: only gh's active account may be read
                // with the primary client. After a `gh auth switch` elsewhere,
                // this org's account is no longer the one gh would use.
                if !primary_may_serve(active_login(&self.0).await.as_deref(), &login) {
                    return Err(GhError::NotAuthenticated.into());
                }
                crate::sync::discovery::sync_org(&self.0.primary(), db, org).await
            }
            None => crate::sync::discovery::sync_org(&self.0.primary(), db, org).await,
        }
    }
}

impl<S: ClientSource> DetailSyncer for Routed<S> {
    async fn sync_details(&self, db: &Db, now: &str) -> Result<DetailRun, DbError> {
        let hook = crate::inbox::recompute_hook;
        let scope = primary_scope(db, active_login(&self.0).await.as_deref())?;
        let mut run = sync_details_scoped(&self.0.primary(), db, &[], now, hook, scope).await?;
        for (id, login) in extras(db)? {
            match self.0.for_account(&login).await {
                Ok(c) => {
                    let r = sync_details_scoped(&c, db, &[], now, hook, Scope::Account(id)).await?;
                    run.batches.extend(r.batches);
                    run.skipped.extend(r.skipped);
                }
                // This account cannot be reached; the others still sync.
                Err(e) => run.batches.push(BatchOutcome {
                    ids: Vec::new(),
                    result: Err(DetailSyncError::Gh(e)),
                }),
            }
        }
        Ok(run)
    }
}

impl<S: ClientSource> SweepSyncer for Routed<S> {
    async fn sweep(&self, db: &Db, now: &str) -> Result<SweepRun, DbError> {
        let hook = crate::inbox::recompute_hook;
        let scope = primary_scope(db, active_login(&self.0).await.as_deref())?;
        let mut run = sweep_closures_scoped(&self.0.primary(), db, now, hook, scope).await?;
        for (id, login) in extras(db)? {
            match self.0.for_account(&login).await {
                Ok(c) => {
                    let r = sweep_closures_scoped(&c, db, now, hook, Scope::Account(id)).await?;
                    run.batches.extend(r.batches);
                    run.skipped.extend(r.skipped);
                }
                Err(e) => run.batches.push(SweepBatch {
                    ids: Vec::new(),
                    result: Err(DetailSyncError::Gh(e)),
                }),
            }
        }
        // Each scoped sweep recorded its own run row, so a later account's
        // success would hide an earlier account's failure (and an account
        // whose token could not be read recorded nothing). Record once, from
        // every batch, with the first failure's code.
        if !run.batches.is_empty() {
            let code = run
                .batches
                .iter()
                .find_map(|b| b.result.as_ref().err())
                .map(|e| crate::sync::sweep::batch_error_code(e).as_str());
            db.record_sync_run(crate::sync::sweep::SWEEP_RUN_SCOPE, now, now, code)?;
        }
        Ok(run)
    }
}
