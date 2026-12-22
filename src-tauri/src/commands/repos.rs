//! The Repos view's backend: every stored repo of the enabled orgs with its
//! clone state, and a Clone command that puts a repo at `<root>/<org>/<repo>`
//! (the configured code root), streaming git's progress and honouring cancel.
//! Cloning is a plain `git clone` over https (a read of GitHub, DOCTRINE C1);
//! it uses the user's own git credentials, like any clone they would run.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::params;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, State};
use tauri_specta::Event;

use crate::commands::worktree::OpenCancels;
use crate::db::{Db, DbError};
use crate::git::clone::{CloneError, clone_streaming_as};
use crate::git::open_worktree::{expand_root, name_ok};
use crate::git::worktree::Git;
use crate::settings;

/// One repo of an enabled org.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct RepoInfo {
    pub repo_id: i32,
    pub org: String,
    pub name: String,
    pub full_name: String,
    pub default_branch: Option<String>,
    pub is_archived: bool,
    /// The clone's folder, when the repo is cloned.
    pub local_path: Option<String>,
    /// Where Clone would put it: `<root>/<org>/<repo>`.
    pub clone_target: String,
    /// Open PRs the user has in this repo (any bucket).
    pub open_prs: i32,
    /// When it was last pushed to, as GitHub reports it.
    pub pushed_at: Option<String>,
    /// The account that syncs its org recently contributed to it (S27).
    pub contributed: bool,
}

/// Why a repo command failed; never includes a path or git's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum RepoCommandError {
    UnknownRepo,
    /// The org or repo name is not a plain path component.
    InvalidName,
    /// The configured code root is not usable.
    InvalidRoot,
    /// The repo is already cloned, or something else is at the target.
    Exists,
    Cancelled,
    /// A clone of this repo is running already.
    CloneRunning,
    GitMissing,
    /// git could not clone it for a reason it did not make clear.
    CloneFailed,
    /// git has no usable credentials for GitHub.
    CloneAuth,
    /// The repo does not exist or this account cannot see it.
    CloneNotFound,
    /// GitHub could not be reached.
    CloneNetwork,
    /// The disk is full.
    CloneDisk,
    Database,
}

impl From<DbError> for RepoCommandError {
    fn from(e: DbError) -> Self {
        match e {
            DbError::UnknownRepoId(_) => Self::UnknownRepo,
            _ => Self::Database,
        }
    }
}

impl From<CloneError> for RepoCommandError {
    fn from(e: CloneError) -> Self {
        match e {
            CloneError::Cancelled => Self::Cancelled,
            CloneError::Exists => Self::Exists,
            CloneError::Spawn => Self::GitMissing,
            CloneError::Path => Self::InvalidRoot,
            CloneError::Failed => Self::CloneFailed,
            CloneError::Auth => Self::CloneAuth,
            CloneError::NotFound => Self::CloneNotFound,
            CloneError::Network => Self::CloneNetwork,
            CloneError::Disk => Self::CloneDisk,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum CloneStep {
    Started,
    Line,
    Done,
}

/// `repos://clone`: real-time progress of one `clone_repo`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "repos://clone")]
pub struct RepoCloneProgress {
    pub repo_id: i32,
    pub step: CloneStep,
    pub path: Option<String>,
    pub line: Option<String>,
}

pub(crate) fn code_root(db: &Db) -> Result<PathBuf, RepoCommandError> {
    let root = db.read(|c| Ok(settings::load(c)?.worktree_root))?;
    let home = crate::platform::home_dir();
    expand_root(&root, home.as_deref()).map_err(|_| RepoCommandError::InvalidRoot)
}

pub fn list_repos_with(db: &Db) -> Result<Vec<RepoInfo>, RepoCommandError> {
    let root = code_root(db)?;
    let rows = db.read(|c| {
        let mut st = c.prepare(
            "SELECT r.id, o.login, r.name, r.full_name, r.default_branch, r.is_archived,
                    r.local_path,
                    (SELECT COUNT(*) FROM pull_request p WHERE p.repo_id = r.id AND p.state = 'OPEN'),
                    r.pushed_at, r.contributed
               FROM repo r JOIN org o ON o.id = r.org_id
              WHERE o.enabled = 1
              ORDER BY lower(o.login), lower(r.name)",
        )?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, bool>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, Option<String>>(8)?,
                r.get::<_, bool>(9)?,
            ))
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })?;
    Ok(rows
        .into_iter()
        .map(
            |(
                id,
                org,
                name,
                full_name,
                default_branch,
                is_archived,
                local,
                prs,
                pushed_at,
                contributed,
            )| {
                let target = root.join(&org).join(&name);
                RepoInfo {
                    repo_id: i32::try_from(id).unwrap_or(i32::MAX),
                    clone_target: target.to_string_lossy().into_owned(),
                    org,
                    name,
                    full_name,
                    default_branch,
                    is_archived,
                    local_path: local.filter(|p| !p.is_empty()),
                    open_prs: i32::try_from(prs).unwrap_or(i32::MAX),
                    pushed_at,
                    contributed,
                }
            },
        )
        .collect())
}

/// Clones repo `repo_id` into `<root>/<org>/<repo>`; `url_for` maps the
/// repo's full name to what git clones from (https GitHub in the app, a
/// local bare repo in tests).
pub fn clone_repo_with(
    db: &Db,
    repo_id: i32,
    cancel: &AtomicBool,
    url_for: impl Fn(&str) -> String,
    on_event: impl FnMut(RepoCloneProgress),
) -> Result<String, RepoCommandError> {
    clone_repo_as(db, repo_id, cancel, url_for, None, on_event)
}

/// The login of the enabled extra account that owns this repo's org, whose
/// token a clone should use; `None` for the primary account.
pub fn clone_account(db: &Db, repo_id: i32) -> Option<String> {
    db.read(|c| {
        use rusqlite::OptionalExtension;
        Ok(c.query_row(
            "SELECT a.login FROM repo r JOIN org o ON o.id = r.org_id
             JOIN account a ON a.id = o.account_id
             WHERE r.id = ?1 AND a.enabled = 1",
            [i64::from(repo_id)],
            |r| r.get::<_, String>(0),
        )
        .optional()?)
    })
    .ok()
    .flatten()
}

/// [`clone_repo_with`] authenticating as an account when `token` is given.
pub fn clone_repo_as(
    db: &Db,
    repo_id: i32,
    cancel: &AtomicBool,
    url_for: impl Fn(&str) -> String,
    token: Option<&str>,
    mut on_event: impl FnMut(RepoCloneProgress),
) -> Result<String, RepoCommandError> {
    let (org, name, full_name, local): (String, String, String, Option<String>) = db.read(|c| {
        use rusqlite::OptionalExtension;
        c.query_row(
            "SELECT o.login, r.name, r.full_name, r.local_path
                   FROM repo r JOIN org o ON o.id = r.org_id WHERE r.id = ?1",
            [i64::from(repo_id)],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?
        .ok_or(DbError::UnknownRepoId(i64::from(repo_id)))
    })?;
    if !name_ok(&org) || !name_ok(&name) {
        return Err(RepoCommandError::InvalidName);
    }
    if local.is_some_and(|p| !p.is_empty()) {
        return Err(RepoCommandError::Exists);
    }
    let target = code_root(db)?.join(&org).join(&name);
    let path = target.to_string_lossy().into_owned();
    let ev = |step, line: Option<String>, path: Option<String>| RepoCloneProgress {
        repo_id,
        step,
        path,
        line,
    };
    on_event(ev(CloneStep::Started, None, Some(path.clone())));
    clone_streaming_as(
        &Git::system(),
        &url_for(&full_name),
        &target,
        cancel,
        token,
        |l| {
            on_event(ev(CloneStep::Line, Some(l), None));
        },
    )?;
    let canonical = crate::platform::plain_path(std::fs::canonicalize(&target).unwrap_or(target));
    let stored = canonical.to_string_lossy().into_owned();
    db.write(|c| {
        c.execute(
            "UPDATE repo SET local_path = ?2 WHERE id = ?1",
            params![i64::from(repo_id), stored],
        )?;
        Ok(())
    })?;
    on_event(ev(CloneStep::Done, None, Some(stored.clone())));
    Ok(stored)
}

fn cancel_key(repo_id: i32) -> String {
    format!("clone:{repo_id}")
}

#[tauri::command]
#[specta::specta]
pub fn list_repos(db: State<'_, Arc<Db>>) -> Result<Vec<RepoInfo>, RepoCommandError> {
    list_repos_with(&db)
}

/// Removes partial clones an earlier crash left under the code root; the
/// start-up step.
pub fn clean_partial_clones(db: &Db) {
    if let Ok(root) = code_root(db) {
        crate::git::clone::clean_partials(&root);
    }
}

/// Clones a repo into the code root, emitting `repos://clone`. `ssh` clones
/// over `git@github.com:` instead of https, for people who sign in with a key.
#[tauri::command]
#[specta::specta]
pub async fn clone_repo(
    app: AppHandle,
    db: State<'_, Arc<Db>>,
    cancels: State<'_, OpenCancels>,
    repo_id: i32,
    ssh: bool,
) -> Result<String, RepoCommandError> {
    // A second clone would remove the first one's half-made folder.
    let flag = cancels.claim(cancel_key(repo_id))?;
    let db = Arc::clone(&db);
    // An org of an enabled extra account clones as that account (https only;
    // SSH uses the user's keys). The token stays in memory for this call.
    let token = match (ssh, clone_account(&db, repo_id)) {
        (false, Some(login)) => match crate::gh::accounts::fetch_token(&login).await {
            Ok(t) => Some(t),
            Err(_) => {
                cancels.remove(&cancel_key(repo_id));
                return Err(RepoCommandError::CloneAuth);
            }
        },
        _ => None,
    };
    let result = tauri::async_runtime::spawn_blocking(move || {
        clone_repo_as(
            &db,
            repo_id,
            &flag,
            move |full| {
                if ssh {
                    format!("git@github.com:{full}.git")
                } else {
                    format!("https://github.com/{full}.git")
                }
            },
            token.as_ref().map(|t| t.expose()),
            |e| {
                let _ = e.emit(&app);
            },
        )
    })
    .await
    .map_err(|_| RepoCommandError::CloneFailed)?;
    cancels.remove(&cancel_key(repo_id));
    result
}

/// Cancels the clone in flight for `repo_id`; no-op when none.
#[tauri::command]
#[specta::specta]
pub fn cancel_clone_repo(cancels: State<'_, OpenCancels>, repo_id: i32) {
    if let Some(flag) = cancels.get(&cancel_key(repo_id)) {
        flag.store(true, Ordering::SeqCst);
    }
}

#[cfg(test)]
#[path = "repos_tests.rs"]
mod repos_tests;
