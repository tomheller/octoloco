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

/// Which phase of a run a `sync://progress` event reports. A run does all
/// of `Discovery` first, then `Detail`, then (when due) `Sweep`, inside one
/// single-flight run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum SyncPhase {
    /// Per-org discovery: one event per enabled org. The default, so a
    /// payload written before phases existed reads as discovery.
    #[default]
    Discovery,
    /// PR detail sync: one event per detail batch.
    Detail,
    /// Closure sweep (about every ten minutes): one event per sweep batch.
    Sweep,
}

/// `sync://progress`: one org (discovery), one detail batch or one sweep
/// batch finished, successfully or not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "sync://progress")]
pub struct SyncProgress {
    /// The phase this event reports (defaults to `Discovery` when absent).
    #[serde(default)]
    pub phase: SyncPhase,
    /// Discovery: login of the org just finished. Detail and sweep: empty
    /// (their batches span orgs).
    pub org: String,
    /// Orgs (discovery) or batches (detail, sweep) finished so far in this
    /// phase, including this one.
    pub done: u32,
    /// Orgs (discovery) or batches (detail, sweep) in this phase.
    pub total: u32,
    /// PRs stored for this org or batch; sweep: PRs it found merged or
    /// closed (0 when it failed).
    pub prs: u32,
    /// Orgs or batches failed so far in this phase.
    pub failed: u32,
    /// This org's or batch's failure, if it failed.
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

/// `sync://done`: the run (discovery, then detail, then the sweep when due)
/// ended; emitted once per run, after `sync_state` is written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "sync://done")]
pub struct SyncDone {
    /// True when every org, the detail phase and the bookkeeping succeeded.
    pub ok: bool,
    pub started_at: String,
    pub finished_at: String,
    /// Run-level failure (listing orgs or writing `sync_state`).
    pub error: Option<SyncErrorCode>,
    pub orgs: Vec<OrgSyncResult>,
    /// PRs whose detail the detail phase stored (0 when absent).
    #[serde(default)]
    pub detail_prs: u32,
    /// The detail phase's first failure, if any. Discovery's stored data
    /// is kept either way.
    pub detail_error: Option<SyncErrorCode>,
    /// Whether the closure sweep ran in this run: about every ten minutes,
    /// only after discovery and detail both succeeded (false when absent).
    #[serde(default)]
    pub sweep_ran: bool,
    /// PRs the sweep found merged or closed (0 when absent).
    #[serde(default)]
    pub sweep_closed: u32,
    /// PRs the sweep could not verify (deleted, hidden, not a PR): left
    /// open (0 when absent).
    #[serde(default)]
    pub sweep_unverifiable: u32,
    /// The sweep's first failure, if any. It never fails the run (`ok` and
    /// `error` ignore it); discovery and detail data are kept.
    #[serde(default)]
    pub sweep_error: Option<SyncErrorCode>,
}

/// Every typed event, for the IPC builder (and thus `bindings.ts`).
pub fn sync_events() -> Events {
    collect_events![SyncProgress, SyncDone]
}

/// Every typed event the app emits: the sync events, `gh://status` and
/// `orgs://refreshed`.
pub fn app_events() -> Events {
    collect_events![
        SyncProgress,
        SyncDone,
        crate::commands::gh_status::GhStatusChanged,
        crate::commands::orgs::OrgsRefreshed,
        crate::commands::worktree::WorktreeProgress,
        crate::commands::repos::RepoCloneProgress,
        crate::commands::repo_catalog::RepoCatalogChanged
    ]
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
