//! `mark_pr_viewed` (U11): records that a PR's detail pane was focused,
//! with the current time and the PR's head sha, through the data lane's
//! `Db::mark_pr_viewed`. Local state only; never starts gh. Failures cross
//! IPC as typed codes only, never the refused value.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use crate::db::writers::now_iso;
use crate::db::{Db, DbError, talk};

/// Why `mark_pr_viewed` failed. Codes only: never the refused value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum MarkViewedError {
    /// The head sha is not a git sha (40 or 64 hex digits).
    BadSha,
    /// The PR id is not a GitHub node id.
    BadPrId,
    /// Writing the local database failed.
    Database,
}

impl From<&DbError> for MarkViewedError {
    fn from(e: &DbError) -> Self {
        match e {
            DbError::InvalidViewed {
                field: "last_viewed_sha",
                ..
            } => Self::BadSha,
            DbError::InvalidViewed { field: "pr_id", .. } => Self::BadPrId,
            _ => Self::Database,
        }
    }
}

/// Marks `pr_id` viewed at `viewed_at` with head `head_sha`.
pub fn mark_pr_viewed_at(
    db: &Db,
    pr_id: &str,
    head_sha: &str,
    viewed_at: &str,
) -> Result<(), MarkViewedError> {
    db.mark_pr_viewed(pr_id, viewed_at, head_sha)
        .map_err(|e| MarkViewedError::from(&e))
}

/// Marks `pr_id` viewed now with head `head_sha`.
pub fn mark_pr_viewed_with(db: &Db, pr_id: &str, head_sha: &str) -> Result<(), MarkViewedError> {
    mark_pr_viewed_at(db, pr_id, head_sha, &now_iso())
}

/// Records that a PR was viewed now at `head_sha` (database only; never
/// starts gh).
#[tauri::command]
#[specta::specta]
pub fn mark_pr_viewed(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    head_sha: String,
) -> Result<(), MarkViewedError> {
    mark_pr_viewed_with(&db, &pr_id, &head_sha)
}

/// Notes that what people wrote was read up to `at`: the conversation, or the
/// review thread `thread_id` (U81; database only).
#[tauri::command]
#[specta::specta]
pub fn mark_talk_seen(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    thread_id: Option<String>,
    at: String,
) -> Result<(), MarkViewedError> {
    db.write(|c| talk::mark_seen(c, &pr_id, thread_id.as_deref(), &at))
        .map_err(|e| MarkViewedError::from(&e))
}

#[cfg(test)]
#[path = "viewed_tests.rs"]
mod viewed_tests;
