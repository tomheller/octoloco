//! Settings > AI assistants (U82): whether the MCP server (`crate::mcp`)
//! answers, and how to connect a client to it. The app itself has no AI.

use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;

use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use serde_json::json;
use specta::Type;
use tauri::State;

use crate::db::{Db, DbResult};

const KEY: &str = "assistant_enabled";

/// What the settings card shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct AssistantSetup {
    pub enabled: bool,
    /// The program an MCP client starts; its one argument is `mcp`.
    pub program: String,
    /// The same as the JSON most clients take.
    pub config: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum AssistantError {
    Database,
}

/// Off unless switched on, also when the setting cannot be read.
pub fn enabled(db: &Db) -> bool {
    let read: DbResult<Option<String>> = db.read(|c| {
        Ok(
            c.query_row("SELECT value FROM setting WHERE key = ?1", [KEY], |r| {
                r.get(0)
            })
            .optional()?,
        )
    });
    read.ok()
        .flatten()
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or(false)
}

pub fn set_enabled_with(db: &Db, on: bool) -> Result<(), AssistantError> {
    db.write(|c| {
        c.execute(
            "INSERT INTO setting (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![KEY, serde_json::to_string(&on)?],
        )?;
        Ok(())
    })
    .map_err(|_| AssistantError::Database)
}

/// `data_dir` is the folder this run was told to use, if any: the server has
/// to be told too.
fn config(program: &str, data_dir: Option<&str>) -> String {
    let mut server = json!({ "command": program, "args": ["mcp"] });
    if let Some(d) = data_dir {
        server["env"] = json!({ "OCTOLOCO_DATA_DIR": d });
    }
    format!("{:#}", json!({ "mcpServers": { "octoloco": server } }))
}

/// The file to start: an AppImage runs from a folder that is gone when the
/// app is closed, and names its own file in `APPIMAGE`.
fn program(exe: &Path, appimage: Option<OsString>) -> String {
    match appimage.filter(|a| !a.is_empty()) {
        Some(a) => a.to_string_lossy().into_owned(),
        None => crate::platform::plain_path(exe.to_path_buf())
            .to_string_lossy()
            .into_owned(),
    }
}

#[tauri::command]
#[specta::specta]
pub fn assistant_setup(db: State<'_, Arc<Db>>) -> AssistantSetup {
    let exe = std::env::current_exe().unwrap_or_else(|_| "octoloco".into());
    let program = program(&exe, std::env::var_os("APPIMAGE"));
    let data_dir = std::env::var("OCTOLOCO_DATA_DIR")
        .ok()
        .filter(|d| !d.is_empty());
    AssistantSetup {
        enabled: enabled(&db),
        config: config(&program, data_dir.as_deref()),
        program,
    }
}

#[tauri::command]
#[specta::specta]
pub fn set_assistant_enabled(db: State<'_, Arc<Db>>, enabled: bool) -> Result<(), AssistantError> {
    set_enabled_with(&db, enabled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn u82_the_setup_names_this_program_and_a_moved_data_folder() {
        let got: serde_json::Value =
            serde_json::from_str(&config(r"C:\Apps\octoloco.exe", None)).unwrap();
        assert_eq!(
            got["mcpServers"]["octoloco"],
            json!({ "command": r"C:\Apps\octoloco.exe", "args": ["mcp"] })
        );
        let got: serde_json::Value = serde_json::from_str(&config("o", Some("/tmp/x"))).unwrap();
        assert_eq!(
            got["mcpServers"]["octoloco"]["env"]["OCTOLOCO_DATA_DIR"],
            "/tmp/x"
        );
    }

    #[test]
    fn u82_an_appimage_is_started_by_its_own_file() {
        let exe = Path::new("/tmp/.mount_x/usr/bin/octoloco");
        assert_eq!(
            program(exe, Some("/apps/O.AppImage".into())),
            "/apps/O.AppImage"
        );
        assert_eq!(program(exe, None), "/tmp/.mount_x/usr/bin/octoloco");
    }
}
