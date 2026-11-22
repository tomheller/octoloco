//! Private PR notes and checklists. These commands only read and write the
//! local database; they have no GitHub or process access.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use crate::db::{self, Db, DbError};

/// Why a local review command failed. Values supplied by the user are never
/// included in an IPC error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum LocalReviewError {
    BadPrId,
    InvalidNote,
    InvalidChecklist,
    Database,
}

impl From<&DbError> for LocalReviewError {
    fn from(error: &DbError) -> Self {
        match error {
            DbError::InvalidLocalState { field: "pr_id", .. } => Self::BadPrId,
            DbError::InvalidLocalState { field: "note", .. } => Self::InvalidNote,
            DbError::InvalidLocalState {
                field: "label" | "checklist",
                ..
            } => Self::InvalidChecklist,
            _ => Self::Database,
        }
    }
}

fn map_db<T>(result: crate::db::DbResult<T>) -> Result<T, LocalReviewError> {
    result.map_err(|error| LocalReviewError::from(&error))
}

/// A checklist row returned to or accepted from the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ChecklistEntry {
    pub label: String,
    pub checked: bool,
}

impl From<db::notes::ChecklistItem> for ChecklistEntry {
    fn from(item: db::notes::ChecklistItem) -> Self {
        Self {
            label: item.label,
            checked: item.checked,
        }
    }
}

impl From<ChecklistEntry> for db::notes::ChecklistItem {
    fn from(item: ChecklistEntry) -> Self {
        Self {
            label: item.label,
            checked: item.checked,
        }
    }
}

pub fn get_pr_note_with(db: &Db, pr_id: &str) -> Result<Option<String>, LocalReviewError> {
    map_db(db.read(|connection| db::notes::get_pr_note(connection, pr_id)))
}

pub fn set_pr_note_with(db: &Db, pr_id: &str, body: &str) -> Result<(), LocalReviewError> {
    map_db(db.set_pr_note(pr_id, body, &crate::db::writers::now_iso()))
}

pub fn get_pr_checklist_with(
    db: &Db,
    pr_id: &str,
) -> Result<Vec<ChecklistEntry>, LocalReviewError> {
    map_db(db.read(|connection| db::notes::get_pr_checklist(connection, pr_id)))
        .map(|items| items.into_iter().map(Into::into).collect())
}

pub fn set_pr_checklist_with(
    db: &Db,
    pr_id: &str,
    items: Vec<ChecklistEntry>,
) -> Result<(), LocalReviewError> {
    let items = items.into_iter().map(Into::into).collect::<Vec<_>>();
    map_db(db.set_pr_checklist(pr_id, &items))
}

#[tauri::command]
#[specta::specta]
pub fn get_pr_note(
    db: State<'_, Arc<Db>>,
    pr_id: String,
) -> Result<Option<String>, LocalReviewError> {
    get_pr_note_with(&db, &pr_id)
}

#[tauri::command]
#[specta::specta]
pub fn set_pr_note(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    body: String,
) -> Result<(), LocalReviewError> {
    set_pr_note_with(&db, &pr_id, &body)
}

#[tauri::command]
#[specta::specta]
pub fn get_pr_checklist(
    db: State<'_, Arc<Db>>,
    pr_id: String,
) -> Result<Vec<ChecklistEntry>, LocalReviewError> {
    get_pr_checklist_with(&db, &pr_id)
}

#[tauri::command]
#[specta::specta]
pub fn set_pr_checklist(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    items: Vec<ChecklistEntry>,
) -> Result<(), LocalReviewError> {
    set_pr_checklist_with(&db, &pr_id, items)
}

#[cfg(test)]
#[path = "local_review_tests.rs"]
mod local_review_tests;
