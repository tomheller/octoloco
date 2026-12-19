//! U35 (#171): "Test" button backend. Runs the saved editor or terminal
//! command with `--version` and reports its exit status.

use std::process::{Command, Stdio};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use crate::commands::settings::get_settings_with;
use crate::db::Db;

const MAX_COMMAND_BYTES: usize = 512;

/// Safe failures; the command text is never included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum TestCommandError {
    Empty,
    InvalidCharacters,
    SpawnFailed,
    Killed,
    Unreadable,
}

/// Which saved command the Settings "Test" button checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum ConfiguredCommand {
    Editor,
    Terminal,
}

pub fn test_command_with(command: &str) -> Result<i32, TestCommandError> {
    if command.len() > MAX_COMMAND_BYTES || command.chars().any(char::is_control) {
        return Err(TestCommandError::InvalidCharacters);
    }
    let mut words = command.split_whitespace();
    let program = words.next().ok_or(TestCommandError::Empty)?;
    let status = Command::new(crate::platform::resolve_program(program))
        .args(words)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| TestCommandError::SpawnFailed)?;
    status.code().ok_or(TestCommandError::Killed)
}

/// Runs the saved editor or terminal command. The text comes from the
/// database, never from the caller.
#[tauri::command]
#[specta::specta]
pub async fn test_configured_command(
    db: State<'_, Arc<Db>>,
    which: ConfiguredCommand,
) -> Result<i32, TestCommandError> {
    let saved = get_settings_with(&db).map_err(|_| TestCommandError::Unreadable)?;
    let command = match which {
        ConfiguredCommand::Editor => saved.editor,
        ConfiguredCommand::Terminal => saved.terminal,
    };
    tauri::async_runtime::spawn_blocking(move || test_command_with(&command))
        .await
        .map_err(|_| TestCommandError::SpawnFailed)?
}
