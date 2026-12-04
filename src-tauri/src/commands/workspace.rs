//! U31 (#226): typed commands that list, create, rename and delete named
//! workspaces over the workspace queries in `db::workspace_crud`.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use crate::db::workspace_crud::WorkspaceRow;
use crate::db::{Db, DbError, DbResult};

/// Why a workspace command failed; never includes a supplied name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum WorkspaceError {
    /// The name is empty, too long or already used.
    InvalidName,
    UnknownWorkspace,
    Database,
}

impl From<&DbError> for WorkspaceError {
    fn from(error: &DbError) -> Self {
        match error {
            DbError::InvalidWorkspace { .. } => Self::InvalidName,
            DbError::UnknownWorkspace(_) => Self::UnknownWorkspace,
            _ => Self::Database,
        }
    }
}

fn map_db<T>(result: DbResult<T>) -> Result<T, WorkspaceError> {
    result.map_err(|error| WorkspaceError::from(&error))
}

/// One workspace as the UI lists it. Ids are `i32` on the wire: specta
/// refuses 64-bit integers in bindings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Workspace {
    pub id: i32,
    pub name: String,
}

fn to_workspace(row: WorkspaceRow) -> Result<Workspace, WorkspaceError> {
    Ok(Workspace {
        id: i32::try_from(row.id).map_err(|_| WorkspaceError::Database)?,
        name: row.name,
    })
}

pub fn list_workspaces_with(db: &Db) -> Result<Vec<Workspace>, WorkspaceError> {
    map_db(db.list_workspaces())?
        .into_iter()
        .map(to_workspace)
        .collect()
}

pub fn create_workspace_with(db: &Db, name: &str) -> Result<i32, WorkspaceError> {
    let id = map_db(db.create_workspace(name))?;
    i32::try_from(id).map_err(|_| WorkspaceError::Database)
}

pub fn rename_workspace_with(db: &Db, id: i32, name: &str) -> Result<(), WorkspaceError> {
    map_db(db.rename_workspace(i64::from(id), name))
}

pub fn delete_workspace_with(db: &Db, id: i32) -> Result<(), WorkspaceError> {
    map_db(db.delete_workspace(i64::from(id)))
}

#[tauri::command]
#[specta::specta]
pub fn list_workspaces(db: State<'_, Arc<Db>>) -> Result<Vec<Workspace>, WorkspaceError> {
    list_workspaces_with(&db)
}

#[tauri::command]
#[specta::specta]
pub fn create_workspace(db: State<'_, Arc<Db>>, name: String) -> Result<i32, WorkspaceError> {
    create_workspace_with(&db, &name)
}

#[tauri::command]
#[specta::specta]
pub fn rename_workspace(
    db: State<'_, Arc<Db>>,
    id: i32,
    name: String,
) -> Result<(), WorkspaceError> {
    rename_workspace_with(&db, id, &name)
}

#[tauri::command]
#[specta::specta]
pub fn delete_workspace(db: State<'_, Arc<Db>>, id: i32) -> Result<(), WorkspaceError> {
    delete_workspace_with(&db, id)
}

#[cfg(test)]
#[path = "workspace_tests.rs"]
mod workspace_tests;
