//! Org commands (S5): `list_orgs`, `refresh_orgs` and `set_org_enabled`.
//!
//! Only enabled orgs are synced, and the user picks them from the viewer's
//! orgs. `list_orgs` answers from the local database only. `refresh_orgs`
//! makes exactly two allow-listed gh reads (`api user` for the viewer's
//! login, then `api user/orgs` pages) and stores the orgs through
//! `Db::upsert_viewer_orgs`, which inserts new orgs disabled and keeps the
//! flag of existing ones. `set_org_enabled` toggles one stored org.
//! Failures come back as typed codes only, never raw text.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;
use tauri::State;

use crate::db::{Db, DbError, orgs::OrgRow};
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
}

impl From<OrgRow> for Org {
    fn from(r: OrgRow) -> Self {
        Self {
            login: r.login,
            enabled: r.enabled,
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
    let me = viewer_login(gh).await?;
    let orgs = fetch_viewer_orgs(gh).await.map_err(gh_err)?;
    let logins: Vec<&str> = orgs.iter().map(|o| o.login.as_str()).collect();
    db.upsert_viewer_orgs(&me, &logins).map_err(db_err)?;
    list_orgs_with(db, gh)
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

/// Fetches the viewer's orgs from GitHub and stores them; new orgs start
/// disabled.
#[tauri::command]
#[specta::specta]
pub async fn refresh_orgs(db: State<'_, Arc<Db>>) -> Result<Vec<Org>, OrgsError> {
    refresh_orgs_with(&db, &RealGhClient).await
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
