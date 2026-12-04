//! S16 (#243): a typed command that sets or clears a repo's ignore flag
//! through the `is_ignored` writer. Discovery and the inbox view read the
//! flag; this command only stores it.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use crate::db::{Db, DbError};

/// Why the command failed; never includes a supplied value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum RepoIgnoreError {
    UnknownRepo,
    Database,
}

impl From<&DbError> for RepoIgnoreError {
    fn from(error: &DbError) -> Self {
        match error {
            DbError::UnknownRepoId(_) => Self::UnknownRepo,
            _ => Self::Database,
        }
    }
}

pub fn set_repo_ignored_with(db: &Db, repo_id: i32, ignored: bool) -> Result<(), RepoIgnoreError> {
    db.set_repo_ignored(i64::from(repo_id), ignored)
        .map_err(|error| RepoIgnoreError::from(&error))
}

#[tauri::command]
#[specta::specta]
pub fn set_repo_ignored(
    db: State<'_, Arc<Db>>,
    repo_id: i32,
    ignored: bool,
) -> Result<(), RepoIgnoreError> {
    set_repo_ignored_with(&db, repo_id, ignored)
}

#[cfg(test)]
#[path = "repo_ignore_tests.rs"]
mod repo_ignore_tests;
