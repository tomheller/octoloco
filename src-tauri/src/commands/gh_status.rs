//! gh install/auth/scope/rate-limit status for the UI (R4).
//!
//! - `get_gh_status` reads the stored result from SQLite only: it never
//!   starts gh, so the UI can call it as often as it likes.
//! - `refresh_gh_status` returns at once; a background task runs the gh
//!   check, stores the result and emits `gh://status`.
//! - `check_gh` (the old live check in the request path) is kept until its
//!   caller moves to the two commands above.
//!
//! A failed check stores and reports only its typed error code: never raw
//! stderr, tokens or env.

use std::future::Future;
use std::sync::Arc;

use crate::commands::triggers::{BoxedSync, app_spawner};
use crate::db::Db;
use crate::db::gh_status::{GhStatusRow, RateLimitRow};
use crate::db::writers::now_iso;
use crate::events::{EventSink, TauriSink};
use crate::gh::{
    check::{GhStatus, RateSample, check_gh as run_check},
    client::{GhClient, RealGhClient},
    error::GhError,
};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;
use tauri_specta::Event;

/// Why `check_gh` failed. Codes only: never raw stderr, tokens or env.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum CheckGhError {
    GhMissing,
    NotAuthenticated,
    RateLimited,
    Network,
    GraphQl,
    Parse,
    Forbidden,
}

impl From<&GhError> for CheckGhError {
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

/// Runs the gh-lane check over any client and maps errors to typed codes.
pub async fn check_with<C: GhClient>(c: &C) -> Result<GhStatus, CheckGhError> {
    run_check(c).await.map_err(|e| CheckGhError::from(&e))
}

/// Returns the gh status (installed, auth, user, scopes, rate limits).
#[tauri::command]
#[specta::specta]
pub async fn check_gh() -> Result<GhStatus, CheckGhError> {
    check_with(&RealGhClient).await
}

impl CheckGhError {
    /// Stable text stored in `gh_status.error_code`: the variant name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::GhMissing => "GhMissing",
            Self::NotAuthenticated => "NotAuthenticated",
            Self::RateLimited => "RateLimited",
            Self::Network => "Network",
            Self::GraphQl => "GraphQl",
            Self::Parse => "Parse",
            Self::Forbidden => "Forbidden",
        }
    }
}

/// A stored check's error as kept in `gh_status.error_code`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum StoredGhError {
    /// A known check error code.
    Code(CheckGhError),
    /// Stored text that is not a known code; its content is never returned.
    Unknown,
}

impl StoredGhError {
    /// Maps stored text to a code: exact variant names only.
    pub fn from_stored(s: &str) -> Self {
        serde_json::from_value::<CheckGhError>(serde_json::Value::String(s.to_owned()))
            .ok()
            .filter(|c| c.as_str() == s)
            .map_or(Self::Unknown, Self::Code)
    }
}

/// The last stored gh check. On a failed check only `error` and
/// `checked_at` carry information: flags are false and lists empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct StoredGhStatus {
    pub installed: bool,
    pub authenticated: bool,
    pub user: Option<String>,
    pub scopes: Vec<String>,
    pub has_read_org: bool,
    pub rate_limits: Vec<RateSample>,
    /// When the check ran.
    pub checked_at: String,
    /// `None` when the check succeeded.
    pub error: Option<StoredGhError>,
}

impl From<GhStatusRow> for StoredGhStatus {
    fn from(r: GhStatusRow) -> Self {
        Self {
            installed: r.installed,
            authenticated: r.authenticated,
            user: r.user_login,
            scopes: r.scopes,
            has_read_org: r.has_read_org,
            rate_limits: r
                .rate_limits
                .into_iter()
                .map(|l| RateSample {
                    resource: l.resource,
                    remaining: l.remaining,
                    limit: l.limit,
                    reset: l.reset,
                })
                .collect(),
            checked_at: r.checked_at,
            error: r.error_code.as_deref().map(StoredGhError::from_stored),
        }
    }
}

/// The row to store for a check result at `at`. A failure keeps only its
/// typed code: no login, scopes, rate limits or flags.
pub fn row_for(result: &Result<GhStatus, CheckGhError>, at: &str) -> GhStatusRow {
    match result {
        Ok(st) => GhStatusRow {
            installed: st.installed,
            authenticated: st.authenticated,
            user_login: st.user.clone(),
            scopes: st.scopes.clone(),
            has_read_org: st.has_read_org,
            rate_limits: st
                .rate_limits
                .iter()
                .map(|l| RateLimitRow {
                    resource: l.resource.clone(),
                    remaining: l.remaining,
                    limit: l.limit,
                    reset: l.reset,
                })
                .collect(),
            checked_at: at.to_string(),
            error_code: None,
        },
        Err(e) => failed_row(*e, at),
    }
}

fn failed_row(e: CheckGhError, at: &str) -> GhStatusRow {
    GhStatusRow {
        installed: false,
        authenticated: false,
        user_login: None,
        scopes: Vec::new(),
        has_read_org: false,
        rate_limits: Vec::new(),
        checked_at: at.to_string(),
        error_code: Some(e.as_str().to_string()),
    }
}

/// `gh://status`: a background gh check finished and its result is stored.
/// The payload is what `get_gh_status` now returns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "gh://status")]
pub struct GhStatusChanged {
    pub status: StoredGhStatus,
}

/// Why `get_gh_status` failed. Codes only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum GhStatusReadError {
    /// Reading the local database failed.
    Database,
}

/// The stored gh status in `db`, `None` before the first check. Reads
/// SQLite only.
pub fn get_gh_status_with(db: &Db) -> Result<Option<StoredGhStatus>, GhStatusReadError> {
    db.gh_status()
        .map(|r| r.map(StoredGhStatus::from))
        .map_err(|_| GhStatusReadError::Database)
}

/// Stores `result` (checked at `at`) and returns what `get_gh_status`
/// reports for it. When the row is refused (say, a scope the allow-list
/// rejects), a `Parse` failure is stored instead, so the stored state never
/// keeps a stale success.
pub fn store_result(db: &Db, result: &Result<GhStatus, CheckGhError>, at: &str) -> StoredGhStatus {
    let mut row = row_for(result, at);
    if db.store_gh_status(&row).is_err() {
        row = failed_row(CheckGhError::Parse, at);
        let _ = db.store_gh_status(&row);
    }
    match db.gh_status() {
        Ok(Some(stored)) => stored.into(),
        _ => row.into(),
    }
}

/// The body of `refresh_gh_status`: hands `check` to `spawn` and returns
/// without polling it, so gh never runs in the request path. The spawned
/// task awaits the check, stores the result with `now()` as its time and
/// emits `gh://status` to `sink`.
pub fn refresh_with<Fut, S, N, F>(db: Arc<Db>, check: Fut, sink: S, now: N, spawn: F)
where
    Fut: Future<Output = Result<GhStatus, CheckGhError>> + Send + 'static,
    S: EventSink + Send + 'static,
    N: FnOnce() -> String + Send + 'static,
    F: FnOnce(BoxedSync),
{
    spawn(Box::pin(async move {
        let result = check.await;
        let status = store_result(&db, &result, &now());
        sink.emit(&GhStatusChanged { status });
    }));
}

/// Returns the stored gh status from SQLite; never starts gh. `None` until
/// the first background check has stored a result.
#[tauri::command]
#[specta::specta]
pub fn get_gh_status(db: State<'_, Arc<Db>>) -> Result<Option<StoredGhStatus>, GhStatusReadError> {
    get_gh_status_with(&db)
}

/// Starts a gh check in the background and returns at once. The result is
/// stored and announced with `gh://status`.
#[tauri::command]
#[specta::specta]
pub fn refresh_gh_status(app: tauri::AppHandle, db: State<'_, Arc<Db>>) {
    refresh_with(
        Arc::clone(&db),
        async { check_with(&RealGhClient).await },
        TauriSink(app),
        now_iso,
        app_spawner(),
    );
}

#[cfg(test)]
#[path = "gh_status_tests.rs"]
mod gh_status_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gh::client::FixtureGhClient;
    use std::collections::HashMap;

    const SECRET: &str = "ghp_SECRET_TOKEN_stderr";

    #[test]
    fn every_gh_error_maps_to_a_typed_code_without_leaking() {
        let table = [
            (GhError::GhMissing, CheckGhError::GhMissing),
            (GhError::NotAuthenticated, CheckGhError::NotAuthenticated),
            (GhError::RateLimited { reset: 7 }, CheckGhError::RateLimited),
            (GhError::Network(SECRET.into()), CheckGhError::Network),
            (GhError::GraphQl(vec![SECRET.into()]), CheckGhError::GraphQl),
            (GhError::Parse(SECRET.into()), CheckGhError::Parse),
            (GhError::Forbidden(SECRET.into()), CheckGhError::Forbidden),
        ];
        for (err, want) in table {
            let got = CheckGhError::from(&err);
            assert_eq!(got, want, "{err:?}");
            let json = serde_json::to_string(&got).expect("serialize");
            assert!(!json.contains("SECRET"), "leak in {json}");
            assert!(!json.contains('7'), "leak in {json}");
        }
    }

    fn fixture(pairs: &[(&str, &str)]) -> FixtureGhClient {
        FixtureGhClient {
            files: pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect::<HashMap<_, _>>(),
        }
    }

    #[tokio::test]
    async fn check_with_returns_status_and_maps_failures() {
        let ok = fixture(&[
            ("auth_status", "  - Token scopes: 'read:org', 'repo'"),
            ("viewer", r#"{"login":"octo"}"#),
            (
                "rate_limit",
                r#"{"resources":{
                    "core":{"limit":5000,"remaining":4999,"reset":1},
                    "graphql":{"limit":5000,"remaining":4000,"reset":2},
                    "search":{"limit":30,"remaining":29,"reset":3}}}"#,
            ),
        ]);
        let st = check_with(&ok).await.expect("status");
        assert_eq!(st.user.as_deref(), Some("octo"));
        assert!(st.has_read_org);
        assert_eq!(st.rate_limits.len(), 3);

        let bad = fixture(&[("auth_status", "x"), ("viewer", "not json")]);
        assert_eq!(check_with(&bad).await, Err(CheckGhError::Parse));
    }

    #[test]
    fn command_is_registered_in_the_ipc_builder() {
        let path = std::env::temp_dir().join("octoloco-check-gh-registered.ts");
        crate::ipc_builder()
            .export(specta_typescript::Typescript::default(), &path)
            .expect("export");
        let ts = std::fs::read_to_string(&path).expect("read");
        assert!(ts.contains("checkGh"), "check_gh not registered");
        assert!(ts.contains("CheckGhError"));
    }
}
