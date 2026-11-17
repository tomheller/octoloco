//! `sync_status` (S9, U3): last start, last success and last error code of
//! every sync scope (`sync`, `discovery:<login>`, `detail`), for the status
//! bar. Reads `sync_state` through the db layer only: no gh call, no
//! network. Stored error text is mapped to a typed code; anything that is
//! not a known code comes back as `Unknown`, never as raw text.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use crate::db::{Db, sync_state::SyncStateRow};
use crate::events::SyncErrorCode;

/// A scope's last error as stored in `sync_state.last_error`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum StoredSyncError {
    /// A known sync error code.
    Code(SyncErrorCode),
    /// Stored text that is not a known code; its content is never returned.
    Unknown,
}

impl StoredSyncError {
    /// Maps stored text to a code: exact variant names only.
    pub fn from_stored(s: &str) -> Self {
        serde_json::from_value::<SyncErrorCode>(serde_json::Value::String(s.to_owned()))
            .ok()
            .filter(|c| c.as_str() == s)
            .map_or(Self::Unknown, Self::Code)
    }
}

/// One scope's sync status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ScopeSyncStatus {
    /// `sync`, `detail` or `discovery:<login>`.
    pub scope: String,
    pub last_started: Option<String>,
    pub last_success: Option<String>,
    /// `None` when the last run succeeded (or none failed yet).
    pub last_error: Option<StoredSyncError>,
}

impl From<SyncStateRow> for ScopeSyncStatus {
    fn from(r: SyncStateRow) -> Self {
        Self {
            last_error: r.last_error.as_deref().map(StoredSyncError::from_stored),
            scope: r.scope,
            last_started: r.last_started,
            last_success: r.last_success,
        }
    }
}

/// Why `sync_status` failed. Codes only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum SyncStatusError {
    /// Reading the local database failed.
    Database,
}

/// Display order: the whole run (`sync`) first, then `detail`, then each
/// `discovery:<login>`, then anything else; ties by scope name.
fn scope_rank(scope: &str) -> u8 {
    match scope {
        "sync" => 0,
        s if s == "detail" || s.starts_with("detail:") => 1,
        s if s.starts_with("discovery:") => 2,
        _ => 3,
    }
}

/// The status of every scope in `db`, deterministically ordered. Empty on
/// a fresh database.
pub fn sync_status_with(db: &Db) -> Result<Vec<ScopeSyncStatus>, SyncStatusError> {
    let rows = db.sync_states().map_err(|_| SyncStatusError::Database)?;
    let mut out: Vec<ScopeSyncStatus> = rows.into_iter().map(ScopeSyncStatus::from).collect();
    out.sort_by(|a, b| (scope_rank(&a.scope), &a.scope).cmp(&(scope_rank(&b.scope), &b.scope)));
    Ok(out)
}

/// Returns each sync scope's last start, last success and last error code.
#[tauri::command]
#[specta::specta]
pub fn sync_status(db: State<'_, Arc<Db>>) -> Result<Vec<ScopeSyncStatus>, SyncStatusError> {
    sync_status_with(&db)
}

#[cfg(test)]
#[path = "sync_status_tests.rs"]
mod sync_status_tests;
