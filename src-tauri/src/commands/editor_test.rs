//! U35 (#171): "Test" button backend. Runs the configured editor or terminal
//! command with `--version` and reports its exit status.

use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};
use specta::Type;

const MAX_COMMAND_BYTES: usize = 512;

/// Safe failures; the supplied command text is never included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum TestCommandError {
    Empty,
    InvalidCharacters,
    SpawnFailed,
    Killed,
}

pub fn test_command_with(command: &str) -> Result<i32, TestCommandError> {
    if command.len() > MAX_COMMAND_BYTES || command.chars().any(char::is_control) {
        return Err(TestCommandError::InvalidCharacters);
    }
    let mut words = command.split_whitespace();
    let program = words.next().ok_or(TestCommandError::Empty)?;
    let status = Command::new(program)
        .args(words)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| TestCommandError::SpawnFailed)?;
    status.code().ok_or(TestCommandError::Killed)
}

#[tauri::command]
#[specta::specta]
pub async fn test_command(command: String) -> Result<i32, TestCommandError> {
    tauri::async_runtime::spawn_blocking(move || test_command_with(&command))
        .await
        .map_err(|_| TestCommandError::SpawnFailed)?
}
