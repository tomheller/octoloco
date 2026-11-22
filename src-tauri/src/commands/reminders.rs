//! Local Waiting PR reminder commands. Reminder state never changes the PR's
//! disposition and these commands have no GitHub or process access.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use crate::db::{Db, DbError};

/// Why a reminder command failed; never includes a supplied value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum ReminderError {
    BadPrId,
    BadTime,
    Database,
}

impl From<&DbError> for ReminderError {
    fn from(error: &DbError) -> Self {
        match error {
            DbError::InvalidLocalState { field: "pr_id", .. } => Self::BadPrId,
            DbError::InvalidLocalState {
                field: "due_at" | "updated_at",
                ..
            } => Self::BadTime,
            _ => Self::Database,
        }
    }
}

fn map_db<T>(result: crate::db::DbResult<T>) -> Result<T, ReminderError> {
    result.map_err(|error| ReminderError::from(&error))
}

/// One locally stored PR follow-up reminder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct PrReminder {
    pub pr_id: String,
    pub due_at: String,
}

pub fn set_pr_reminder_with(db: &Db, pr_id: &str, due_at: &str) -> Result<(), ReminderError> {
    map_db(db.set_pr_reminder(pr_id, due_at, &crate::db::writers::now_iso()))
}

pub fn clear_pr_reminder_with(db: &Db, pr_id: &str) -> Result<(), ReminderError> {
    map_db(db.clear_pr_reminder(pr_id))
}

pub fn get_pr_reminder_with(db: &Db, pr_id: &str) -> Result<Option<String>, ReminderError> {
    map_db(db.read(|connection| crate::db::reminders::get_pr_reminder(connection, pr_id)))
}

pub fn list_pr_reminders_with(db: &Db) -> Result<Vec<PrReminder>, ReminderError> {
    map_db(db.read(|connection| {
        let mut statement =
            connection.prepare("SELECT pr_id, due_at FROM pr_reminder ORDER BY due_at, pr_id")?;
        let rows = statement.query_map([], |row| {
            Ok(PrReminder {
                pr_id: row.get(0)?,
                due_at: row.get(1)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }))
}

#[tauri::command]
#[specta::specta]
pub fn set_pr_reminder(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    due_at: String,
) -> Result<(), ReminderError> {
    set_pr_reminder_with(&db, &pr_id, &due_at)
}

#[tauri::command]
#[specta::specta]
pub fn clear_pr_reminder(db: State<'_, Arc<Db>>, pr_id: String) -> Result<(), ReminderError> {
    clear_pr_reminder_with(&db, &pr_id)
}

#[tauri::command]
#[specta::specta]
pub fn get_pr_reminder(
    db: State<'_, Arc<Db>>,
    pr_id: String,
) -> Result<Option<String>, ReminderError> {
    get_pr_reminder_with(&db, &pr_id)
}

#[tauri::command]
#[specta::specta]
pub fn list_pr_reminders(db: State<'_, Arc<Db>>) -> Result<Vec<PrReminder>, ReminderError> {
    list_pr_reminders_with(&db)
}

#[cfg(test)]
#[path = "reminders_command_tests.rs"]
mod reminders_command_tests;
