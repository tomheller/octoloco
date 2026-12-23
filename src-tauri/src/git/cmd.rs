//! Runs `git -C <dir> <args...>` as an argument array and maps failures to
//! a typed [`GitError`]. Prompts are disabled so a missing credential fails
//! instead of hanging; output is forced to the C locale; repository
//! variables inherited from a parent git are dropped.

use std::path::Path;
use std::process::Command;

/// Typed errors for local git work.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GitError {
    #[error("git is not installed")]
    GitMissing,
    /// git ran and exited non-zero; `stderr` is its first line.
    #[error("git {op} failed: {stderr}")]
    Failed { op: String, stderr: String },
    #[error("no pull request {0} is stored")]
    UnknownPr(String),
    #[error("repo {0} has no local clone mapped")]
    NotCloned(String),
    #[error("repo {0} has no `origin` remote")]
    NoOrigin(String),
    #[error("worktree path: {0}")]
    Layout(String),
    #[error("{0} already exists and is not this PR's worktree")]
    PathTaken(String),
    #[error("database: {0}")]
    Db(String),
}

impl From<rusqlite::Error> for GitError {
    fn from(e: rusqlite::Error) -> Self {
        GitError::Db(e.to_string())
    }
}

impl From<crate::db::DbError> for GitError {
    fn from(e: crate::db::DbError) -> Self {
        GitError::Db(e.to_string())
    }
}

/// `git -C dir args...`; stdout on success.
pub fn git(dir: &Path, args: &[&str]) -> Result<String, GitError> {
    git_bytes(dir, args).map(|out| String::from_utf8_lossy(&out).into_owned())
}

/// [`git`] for output that need not be text.
pub fn git_bytes(dir: &Path, args: &[&str]) -> Result<Vec<u8>, GitError> {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(dir)
        .args(args)
        // A hook or parent git may export these; they would point git at
        // another repository than `dir`.
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .envs(crate::platform::tool_path().map(|p| ("PATH", p)));
    crate::platform::hide_window(&mut cmd);
    let out = cmd.output().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => GitError::GitMissing,
        _ => GitError::Failed {
            op: args.first().unwrap_or(&"").to_string(),
            stderr: e.to_string(),
        },
    })?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(GitError::Failed {
            op: args.first().unwrap_or(&"").to_string(),
            stderr: stderr.lines().next().unwrap_or("").trim().to_string(),
        });
    }
    Ok(out.stdout)
}
