//! U32 (#189): typed commands that mute a repo and list a workspace's repos
//! with their mute state. Muted repos are excluded from `v_inbox` by the view,
//! so these commands only store and report the flag.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use crate::db::{Db, DbError, DbResult};

/// Why a repo mute command failed; never includes a supplied value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum RepoMuteError {
    UnknownRepo,
    Database,
}

impl From<&DbError> for RepoMuteError {
    fn from(error: &DbError) -> Self {
        match error {
            DbError::UnknownRepoId(_) => Self::UnknownRepo,
            _ => Self::Database,
        }
    }
}

fn map_db<T>(result: DbResult<T>) -> Result<T, RepoMuteError> {
    result.map_err(|error| RepoMuteError::from(&error))
}

/// One repo of a workspace with its stored mute. Ids are `i32` on the wire:
/// specta refuses 64-bit integers in bindings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct WorkspaceRepo {
    pub repo_id: i32,
    pub full_name: String,
    pub muted: bool,
    /// Whether the repo is ignored (`repo.is_ignored`).
    #[specta(optional)]
    pub ignored: bool,
}

pub fn set_repo_muted_with(db: &Db, repo_id: i32, muted: bool) -> Result<(), RepoMuteError> {
    map_db(db.set_repo_muted(i64::from(repo_id), muted))
}

pub fn list_workspace_repos_with(
    db: &Db,
    workspace_id: i32,
) -> Result<Vec<WorkspaceRepo>, RepoMuteError> {
    let rows = map_db(db.workspace_repos(i64::from(workspace_id)))?;
    let ignored: std::collections::HashSet<i64> = map_db(db.list_ignored_repos())?
        .into_iter()
        .map(|r| r.repo_id)
        .collect();
    rows.into_iter()
        .map(|row| {
            Ok(WorkspaceRepo {
                repo_id: i32::try_from(row.repo_id).map_err(|_| RepoMuteError::Database)?,
                full_name: row.full_name,
                muted: row.is_muted,
                ignored: ignored.contains(&row.repo_id),
            })
        })
        .collect()
}

#[tauri::command]
#[specta::specta]
pub fn set_repo_muted(
    db: State<'_, Arc<Db>>,
    repo_id: i32,
    muted: bool,
) -> Result<(), RepoMuteError> {
    set_repo_muted_with(&db, repo_id, muted)
}

#[tauri::command]
#[specta::specta]
pub fn list_workspace_repos(
    db: State<'_, Arc<Db>>,
    workspace_id: i32,
) -> Result<Vec<WorkspaceRepo>, RepoMuteError> {
    list_workspace_repos_with(&db, workspace_id)
}

#[cfg(test)]
#[path = "repo_mute_command_tests.rs"]
mod repo_mute_command_tests;
