//! Typed local settings commands. Values are stored in the SQLite settings table.

use std::sync::Arc;

use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use crate::db::{Db, DbError, DbResult};

/// D3 settings plus the local editor and terminal command preferences.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct SettingsView {
    pub stale_days: u32,
    pub sync_interval_s: u32,
    pub sweep_interval_s: u32,
    pub worktree_root: String,
    pub muted_bots: Vec<String>,
    pub ignored_checks: Vec<String>,
    pub hide_drafts: bool,
    pub editor: String,
    pub terminal: String,
}

impl Default for SettingsView {
    fn default() -> Self {
        let d3 = crate::settings::Settings::default();
        Self {
            stale_days: d3.stale_days,
            sync_interval_s: d3.sync_interval_s,
            sweep_interval_s: d3.sweep_interval_s,
            worktree_root: d3.worktree_root,
            muted_bots: d3.muted_bots,
            ignored_checks: d3.ignored_checks,
            hide_drafts: d3.hide_drafts,
            editor: String::new(),
            terminal: String::new(),
        }
    }
}

/// Safe settings failures; values supplied by the caller are never included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum SettingsError {
    InvalidEditor,
    InvalidTerminal,
    Database,
}

const MAX_COMMAND_BYTES: usize = 512;

fn valid_command(value: &str) -> bool {
    value.len() <= MAX_COMMAND_BYTES && !value.chars().any(char::is_control)
}

fn load_command(conn: &rusqlite::Connection, key: &str) -> DbResult<String> {
    let raw: Option<String> = conn
        .query_row("SELECT value FROM setting WHERE key = ?1", [key], |row| {
            row.get(0)
        })
        .optional()?;
    Ok(raw
        .and_then(|json| serde_json::from_str::<String>(&json).ok())
        .filter(|value| valid_command(value))
        .unwrap_or_default())
}

fn save_command(conn: &rusqlite::Connection, key: &str, value: &str) -> DbResult<()> {
    conn.execute(
        "INSERT INTO setting (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        rusqlite::params![key, serde_json::to_string(value)?],
    )?;
    Ok(())
}

impl From<DbError> for SettingsError {
    fn from(_: DbError) -> Self {
        Self::Database
    }
}

fn map_db<T>(result: DbResult<T>) -> Result<T, SettingsError> {
    result.map_err(SettingsError::from)
}

pub fn get_settings_with(db: &Db) -> Result<SettingsView, SettingsError> {
    map_db(db.read(|connection| {
        let d3 = crate::settings::load(connection)?;
        Ok(SettingsView {
            stale_days: d3.stale_days,
            sync_interval_s: d3.sync_interval_s,
            sweep_interval_s: d3.sweep_interval_s,
            worktree_root: d3.worktree_root,
            muted_bots: d3.muted_bots,
            ignored_checks: d3.ignored_checks,
            hide_drafts: d3.hide_drafts,
            editor: load_command(connection, "editor")?,
            terminal: load_command(connection, "terminal")?,
        })
    }))
}

pub fn set_settings_with(db: &Db, settings: &SettingsView) -> Result<(), SettingsError> {
    if !valid_command(&settings.editor) {
        return Err(SettingsError::InvalidEditor);
    }
    if !valid_command(&settings.terminal) {
        return Err(SettingsError::InvalidTerminal);
    }
    map_db(db.write(|connection| {
        crate::settings::save(
            connection,
            &crate::settings::Settings {
                stale_days: settings.stale_days,
                sync_interval_s: settings.sync_interval_s,
                sweep_interval_s: settings.sweep_interval_s,
                worktree_root: settings.worktree_root.clone(),
                muted_bots: settings.muted_bots.clone(),
                ignored_checks: settings.ignored_checks.clone(),
                hide_drafts: settings.hide_drafts,
            },
        )?;
        save_command(connection, "editor", &settings.editor)?;
        save_command(connection, "terminal", &settings.terminal)
    }))
}

#[tauri::command]
#[specta::specta]
pub fn get_settings(db: State<'_, Arc<Db>>) -> Result<SettingsView, SettingsError> {
    get_settings_with(&db)
}

#[tauri::command]
#[specta::specta]
pub fn set_settings(db: State<'_, Arc<Db>>, settings: SettingsView) -> Result<(), SettingsError> {
    set_settings_with(&db, &settings)
}

#[cfg(test)]
#[path = "settings_command_tests.rs"]
mod settings_command_tests;
