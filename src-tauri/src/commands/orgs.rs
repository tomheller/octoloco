//! Org commands (S5): `list_orgs`, `refresh_orgs` and `set_org_enabled`.
//!
//! Only enabled orgs are synced, and the user picks them from the viewer's
//! orgs. `list_orgs` answers from the local database only. `refresh_orgs`
//! returns at once with the stored orgs and runs no gh in the request path
//! (R4): a background task runs [`refresh_orgs_with`], which makes exactly
//! two allow-listed gh reads (`api user` for the viewer's login, then
//! `api user/orgs` pages) and stores the orgs through
//! `Db::upsert_viewer_orgs` (new orgs disabled, existing flags kept), then
//! emits `orgs://refreshed` with success or a typed error code.
//! `set_org_enabled` toggles one stored org. Failures come back as typed
//! codes only, never raw text.

use std::future::Future;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;
use tauri::State;
use tauri_specta::Event;

use crate::commands::triggers::{BoxedSync, app_spawner};
use crate::db::{Db, DbError, orgs::OrgRow};
use crate::events::{EventSink, TauriSink};
use crate::gh::{
    client::{GhClient, RealGhClient},
    error::GhError,
    orgs::{OrgsClient, fetch_viewer_orgs},
};

/// One stored org as the UI shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Org {
    pub login: String,
    pub enabled: bool,
    /// The signed-in account's own namespace, not an organisation.
    pub personal: bool,
}

impl From<OrgRow> for Org {
    fn from(r: OrgRow) -> Self {
        Self {
            login: r.login,
            enabled: r.enabled,
            personal: r.personal,
        }
    }
}

/// Why an org command failed. Codes only: never raw stderr, logins,
/// tokens or SQL text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum OrgsError {
    GhMissing,
    NotAuthenticated,
    RateLimited,
    Network,
    GraphQl,
    Parse,
    Forbidden,
    /// A login (an org's or the viewer's) is not a valid GitHub login; the
    /// whole batch was refused.
    InvalidLogin,
    /// No stored org has that login.
    UnknownOrg,
    /// More than one stored org matches that login.
    AmbiguousOrg,
    /// Reading or writing the local database failed.
    Database,
}

impl From<&GhError> for OrgsError {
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

impl From<&DbError> for OrgsError {
    fn from(e: &DbError) -> Self {
        match e {
            DbError::InvalidOrgLogin(_) | DbError::MissingMe => Self::InvalidLogin,
            DbError::UnknownOrg(_) => Self::UnknownOrg,
            DbError::AmbiguousOrg(_) => Self::AmbiguousOrg,
            _ => Self::Database,
        }
    }
}

fn db_err(e: DbError) -> OrgsError {
    OrgsError::from(&e)
}

fn gh_err(e: GhError) -> OrgsError {
    OrgsError::from(&e)
}

/// Every stored org with its flag. Reads the local database only: the gh
/// client is accepted so tests can prove it is never touched, and it is
/// never used.
pub fn list_orgs_with<C: GhClient + OrgsClient>(db: &Db, _gh: &C) -> Result<Vec<Org>, OrgsError> {
    Ok(db
        .list_orgs()
        .map_err(db_err)?
        .into_iter()
        .map(Org::from)
        .collect())
}

/// The authenticated viewer's login, read the way `check_gh` reads it:
/// `api user` -> `login`, trimmed, non-empty, no control characters. The
/// database checks it strictly as a GitHub login before storing.
async fn viewer_login<C: GhClient>(c: &C) -> Result<String, OrgsError> {
    let viewer = c.viewer().await.map_err(gh_err)?;
    viewer
        .get("login")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty() && !t.chars().any(char::is_control))
        .map(str::to_string)
        .ok_or(OrgsError::Parse)
}

/// Fetches the viewer's login and orgs through gh, then stores the orgs
/// for that viewer (new ones disabled, existing flags untouched) and
/// returns every stored org. Any failure stores nothing.
pub async fn refresh_orgs_with<C: GhClient + OrgsClient>(
    db: &Db,
    gh: &C,
) -> Result<Vec<Org>, OrgsError> {
    refresh(db, gh, false).await
}

/// [`refresh_orgs_with`] that also offers the viewer's own namespace, so
/// repos in the personal space can be enabled like an org's: `org:` searches
/// and the repo catalog read a user login the same way. Enterprise Managed
/// User logins (with an underscore) have no personal repos and are left out.
pub async fn refresh_account_with<C: GhClient + OrgsClient>(
    db: &Db,
    gh: &C,
) -> Result<Vec<Org>, OrgsError> {
    refresh(db, gh, true).await
}

async fn refresh<C: GhClient + OrgsClient>(
    db: &Db,
    gh: &C,
    with_self: bool,
) -> Result<Vec<Org>, OrgsError> {
    let me = viewer_login(gh).await?;
    let orgs = fetch_viewer_orgs(gh).await.map_err(gh_err)?;
    let mut logins: Vec<&str> = orgs.iter().map(|o| o.login.as_str()).collect();
    if with_self
        && crate::gh::discovery::login_ok(&me)
        && !logins.iter().any(|l| l.eq_ignore_ascii_case(&me))
    {
        logins.push(&me);
    }
    db.upsert_viewer_orgs(&me, &logins).map_err(db_err)?;
    list_orgs_with(db, gh)
}

/// Refreshes the primary account's orgs, then each enabled extra account's
/// (as that account). An org another account already owns stays with it.
/// The primary's result is the call's result; an extra that cannot be
/// reached is skipped.
pub async fn refresh_all_orgs<S: crate::commands::routing::ClientSource>(
    db: &Db,
    src: &S,
) -> Result<Vec<Org>, OrgsError>
where
    S::Client: OrgsClient,
{
    let primary = refresh_account_with(db, &src.primary()).await;
    for a in db
        .list_accounts()
        .map_err(db_err)?
        .into_iter()
        .filter(|a| a.enabled)
    {
        // A failure never stops the others, but the account says so.
        let result = match src.for_account(&a.login).await {
            Ok(c) => refresh_account_with(db, &c).await.map(drop),
            Err(e) => Err(gh_err(e)),
        };
        if let Err(e) = result {
            tracing::warn!(account = %a.login, error = ?e, "orgs could not be read");
        }
        crate::commands::accounts::set_account_error(db, &a.login, result.err());
    }
    match primary {
        Ok(_) => list_orgs_with(db, &RealGhClient),
        Err(e) => Err(e),
    }
}

/// `orgs://refreshed`: a background org refresh finished. Carries only
/// whether it succeeded and, if not, its typed code; the UI re-reads the
/// orgs with `list_orgs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "orgs://refreshed")]
pub struct OrgsRefreshed {
    pub ok: bool,
    /// `None` when the refresh succeeded.
    pub error: Option<OrgsError>,
}

impl OrgsRefreshed {
    /// The event for a finished refresh.
    pub fn from_result<T>(r: &Result<T, OrgsError>) -> Self {
        Self {
            ok: r.is_ok(),
            error: r.as_ref().err().copied(),
        }
    }
}

/// Hands `refresh` (a [`refresh_orgs_with`] run) to `spawn` without
/// polling it, so no gh runs in the request path. The spawned task awaits
/// it and emits `orgs://refreshed` to `sink`.
pub fn refresh_in_background<Fut, S, F>(refresh: Fut, sink: S, spawn: F)
where
    Fut: Future<Output = Result<Vec<Org>, OrgsError>> + Send + 'static,
    S: EventSink + Send + 'static,
    F: FnOnce(BoxedSync),
{
    spawn(Box::pin(async move {
        let result = refresh.await;
        sink.emit(&OrgsRefreshed::from_result(&result));
    }));
}

/// The body of `refresh_orgs`: starts the background refresh on `db`, then
/// returns the orgs already stored (database only).
pub fn start_refresh_orgs<S, F>(db: &Arc<Db>, sink: S, spawn: F) -> Result<Vec<Org>, OrgsError>
where
    S: EventSink + Send + 'static,
    F: FnOnce(BoxedSync),
{
    let bg = Arc::clone(db);
    refresh_in_background(
        async move { refresh_all_orgs(&bg, &crate::commands::routing::SystemClients).await },
        sink,
        spawn,
    );
    list_orgs_with(db, &RealGhClient)
}

/// Sets `enabled` on one stored org (matched case-insensitively).
pub fn set_org_enabled_with(db: &Db, login: &str, enabled: bool) -> Result<(), OrgsError> {
    db.set_org_enabled(login, enabled).map_err(db_err)
}

/// Returns every stored org with its enabled flag (database only).
#[tauri::command]
#[specta::specta]
pub fn list_orgs(db: State<'_, Arc<Db>>) -> Result<Vec<Org>, OrgsError> {
    list_orgs_with(&db, &RealGhClient)
}

/// Starts fetching the viewer's orgs from GitHub in the background and
/// returns the orgs stored so far at once. When the fetch has stored the
/// orgs (new ones disabled), `orgs://refreshed` announces it.
#[tauri::command]
#[specta::specta]
pub fn refresh_orgs(app: tauri::AppHandle, db: State<'_, Arc<Db>>) -> Result<Vec<Org>, OrgsError> {
    start_refresh_orgs(&db, TauriSink(app), app_spawner())
}

/// Enables or disables syncing of one stored org.
#[tauri::command]
#[specta::specta]
pub fn set_org_enabled(
    db: State<'_, Arc<Db>>,
    login: String,
    enabled: bool,
) -> Result<(), OrgsError> {
    set_org_enabled_with(&db, &login, enabled)
}

#[cfg(test)]
#[path = "orgs_tests.rs"]
mod orgs_tests;

#[cfg(test)]
#[path = "orgs_refresh_tests.rs"]
mod orgs_refresh_tests;
