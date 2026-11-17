//! Event names and payload types emitted to the frontend (S9).
//!
//! Payloads carry org logins, counts and typed error codes only: never
//! tokens, environment, or raw `gh` stderr.

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri_specta::{Event, Events, collect_events};

/// Name of the per-org progress event.
pub const SYNC_PROGRESS: &str = "sync://progress";
/// Name of the end-of-run event.
pub const SYNC_DONE: &str = "sync://done";

/// Why one org (or the whole run) failed. Codes only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum SyncErrorCode {
    GhMissing,
    NotAuthenticated,
    RateLimited,
    Network,
    GraphQl,
    Parse,
    Forbidden,
    /// A discovered PR came without GitHub node ids.
    MissingNodeId,
    /// Reading or writing the local database failed.
    Database,
}

impl SyncErrorCode {
    /// Stable text stored in `sync_state.last_error`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::GhMissing => "GhMissing",
            Self::NotAuthenticated => "NotAuthenticated",
            Self::RateLimited => "RateLimited",
            Self::Network => "Network",
            Self::GraphQl => "GraphQl",
            Self::Parse => "Parse",
            Self::Forbidden => "Forbidden",
            Self::MissingNodeId => "MissingNodeId",
            Self::Database => "Database",
        }
    }
}

/// `sync://progress`: one org finished (successfully or not).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "sync://progress")]
pub struct SyncProgress {
    /// Login of the org just finished.
    pub org: String,
    /// Orgs finished so far in this run, including this one.
    pub done: u32,
    /// Orgs in this run.
    pub total: u32,
    /// PRs stored for this org (0 when it failed).
    pub prs: u32,
    /// Orgs failed so far in this run.
    pub failed: u32,
    /// This org's failure, if it failed.
    pub error: Option<SyncErrorCode>,
}

/// One org's result inside `sync://done`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct OrgSyncResult {
    pub org: String,
    pub ok: bool,
    /// PRs stored (0 when it failed).
    pub prs: u32,
    pub error: Option<SyncErrorCode>,
}

/// `sync://done`: the run ended; emitted once per run, after `sync_state`
/// is written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "sync://done")]
pub struct SyncDone {
    /// True when every org and the bookkeeping succeeded.
    pub ok: bool,
    pub started_at: String,
    pub finished_at: String,
    /// Run-level failure (listing orgs or writing `sync_state`).
    pub error: Option<SyncErrorCode>,
    pub orgs: Vec<OrgSyncResult>,
}

/// Every typed event, for the IPC builder (and thus `bindings.ts`).
pub fn sync_events() -> Events {
    collect_events![SyncProgress, SyncDone]
}

/// Where events go. The app emits through Tauri; tests record.
pub trait EventSink {
    fn emit<E: Event + Serialize + Clone>(&self, event: &E);
}

/// Emits through a running Tauri app. Emit failures are dropped: a missing
/// listener must never fail a sync.
pub struct TauriSink<R: tauri::Runtime>(pub tauri::AppHandle<R>);

impl<R: tauri::Runtime> EventSink for TauriSink<R> {
    fn emit<E: Event + Serialize + Clone>(&self, event: &E) {
        let _ = event.emit(&self.0);
    }
}
