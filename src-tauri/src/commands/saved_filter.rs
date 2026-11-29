//! Saved filter commands (U27): `list_saved_filters`, `save_saved_filter` and
//! `remove_saved_filter` over the `saved_filter` table. The web side owns the
//! filter JSON (`serializeFilters` in `query.ts`); here it is only checked to
//! be a JSON object. Failures cross IPC as typed codes only, never the value.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use crate::db::{Db, DbError};

/// Longest accepted saved filter name, in characters (matches the web side).
pub const MAX_NAME_CHARS: usize = 100;

/// Why a saved filter command failed. Codes only: never the refused value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum SavedFilterError {
    /// The name is empty after trimming, or longer than `MAX_NAME_CHARS`.
    BadName,
    /// The query is not a JSON object.
    BadQuery,
    /// No saved filter has that id.
    NotFound,
    /// Reading or writing the local database failed.
    Database,
}

impl From<&DbError> for SavedFilterError {
    fn from(_: &DbError) -> Self {
        Self::Database
    }
}

fn map_db<T>(result: crate::db::DbResult<T>) -> Result<T, SavedFilterError> {
    result.map_err(|error| SavedFilterError::from(&error))
}

/// One saved filter as stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct SavedFilterRow {
    pub id: i32,
    pub name: String,
    pub query_json: String,
}

/// Checks a name and returns it trimmed.
fn checked_name(name: &str) -> Result<&str, SavedFilterError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_NAME_CHARS {
        return Err(SavedFilterError::BadName);
    }
    Ok(trimmed)
}

/// Checks that `query_json` is a JSON object.
fn checked_query(query_json: &str) -> Result<(), SavedFilterError> {
    match serde_json::from_str::<serde_json::Value>(query_json) {
        Ok(value) if value.is_object() => Ok(()),
        _ => Err(SavedFilterError::BadQuery),
    }
}

/// Every saved filter, in the user's order (`sort_order`, then `id`).
pub fn list_saved_filters_with(db: &Db) -> Result<Vec<SavedFilterRow>, SavedFilterError> {
    map_db(db.read(|connection| {
        let mut statement = connection
            .prepare("SELECT id, name, query_json FROM saved_filter ORDER BY sort_order, id")?;
        let rows = statement.query_map([], |row| {
            Ok(SavedFilterRow {
                id: row.get(0)?,
                name: row.get(1)?,
                query_json: row.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }))
}

/// Saves a filter under `name` and returns its id. New filters go last.
pub fn save_saved_filter_with(
    db: &Db,
    name: &str,
    query_json: &str,
) -> Result<i32, SavedFilterError> {
    let name = checked_name(name)?;
    checked_query(query_json)?;
    map_db(db.write(|connection| {
        let next_order: i64 = connection.query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM saved_filter",
            [],
            |row| row.get(0),
        )?;
        connection.execute(
            "INSERT INTO saved_filter (name, query_json, sort_order) VALUES (?1, ?2, ?3)",
            rusqlite::params![name, query_json, next_order],
        )?;
        let id = connection.last_insert_rowid();
        Ok(i32::try_from(id).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(0, id))?)
    }))
}

/// Deletes the saved filter `id`; `NotFound` when there is none.
pub fn remove_saved_filter_with(db: &Db, id: i32) -> Result<(), SavedFilterError> {
    let removed = map_db(db.write(|connection| {
        Ok(connection.execute("DELETE FROM saved_filter WHERE id = ?1", [id])?)
    }))?;
    if removed == 0 {
        return Err(SavedFilterError::NotFound);
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn list_saved_filters(db: State<'_, Arc<Db>>) -> Result<Vec<SavedFilterRow>, SavedFilterError> {
    list_saved_filters_with(&db)
}

#[tauri::command]
#[specta::specta]
pub fn save_saved_filter(
    db: State<'_, Arc<Db>>,
    name: String,
    query_json: String,
) -> Result<i32, SavedFilterError> {
    save_saved_filter_with(&db, &name, &query_json)
}

#[tauri::command]
#[specta::specta]
pub fn remove_saved_filter(db: State<'_, Arc<Db>>, id: i32) -> Result<(), SavedFilterError> {
    remove_saved_filter_with(&db, id)
}

#[cfg(test)]
#[path = "saved_filter_tests.rs"]
mod saved_filter_tests;
