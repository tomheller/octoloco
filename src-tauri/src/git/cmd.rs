//! Runs `git -C <dir> <args...>` as an argument array and maps failures to
//! a typed [`GitError`]. Prompts are disabled so a missing credential fails
//! instead of hanging; output is forced to the C locale; repository
//! variables inherited from a parent git are dropped.

use std::io::Read as _;
use std::path::Path;
use std::process::{Command, Stdio};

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

/// `git -C dir args...`, not started yet.
fn command(dir: &Path, args: &[&str]) -> Command {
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
    cmd
}

fn not_run(args: &[&str], e: &std::io::Error) -> GitError {
    match e.kind() {
        std::io::ErrorKind::NotFound => GitError::GitMissing,
        _ => GitError::Failed {
            op: args.first().unwrap_or(&"").to_string(),
            stderr: e.to_string(),
        },
    }
}

/// The first `most` bytes `git grep` and the like write, and whether there
/// was more. Exit code 1 is an answer there: nothing was found.
pub fn git_capped(dir: &Path, args: &[&str], most: u64) -> Result<(Vec<u8>, bool), GitError> {
    let failed = |e: std::io::Error| not_run(args, &e);
    let mut child = command(dir, args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(failed)?;
    let mut out = Vec::new();
    let read = match child.stdout.take() {
        Some(pipe) => pipe.take(most + 1).read_to_end(&mut out),
        None => Ok(0),
    };
    let more = out.len() as u64 > most;
    if more || read.is_err() {
        // It has more to say than anyone wants to read.
        let _ = child.kill();
    }
    let status = child.wait().map_err(failed)?;
    read.map_err(failed)?;
    if !more && !matches!(status.code(), Some(0 | 1)) {
        return Err(GitError::Failed {
            op: args.first().unwrap_or(&"").to_string(),
            stderr: String::new(),
        });
    }
    Ok((out, more))
}

/// [`git`] for output that need not be text.
pub fn git_bytes(dir: &Path, args: &[&str]) -> Result<Vec<u8>, GitError> {
    let out = command(dir, args).output().map_err(|e| not_run(args, &e))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(GitError::Failed {
            op: args.first().unwrap_or(&"").to_string(),
            stderr: stderr.lines().next().unwrap_or("").trim().to_string(),
        });
    }
    Ok(out.stdout)
}
