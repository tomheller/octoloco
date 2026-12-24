//! Worktree commands (W2, W4, W9): `list_worktrees`, `open_worktree` and
//! `remove_worktree` over the git lane's worktree functions and the
//! `worktree` table. Opening streams `worktree://progress` events and can
//! be cancelled with `cancel_open_worktree`; removal needs an explicit
//! confirmation and git's clean-status check. Failures cross IPC as typed
//! codes only, never git output or paths.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, State};
use tauri_specta::Event;

use crate::commands::editor_test::ConfiguredCommand;
use crate::commands::settings::get_settings_with;
use crate::db::{Db, DbError};
use crate::git::cmd::{GitError, git};
use crate::git::open_worktree::{
    APP_BRANCHES, expand_root, fetch_pr_branch, pr_branch, worktrees_dir,
};
use crate::git::progress::{Progress, ProgressError, create_worktree_streaming};
use crate::git::reconcile::{
    adopt_worktrees, linked_worktrees, mapped_clones, reconcile_worktrees,
};
use crate::git::worktree::{Git, WorktreeError, remove_worktree as git_remove_worktree};
use crate::settings;

/// Why a worktree command failed. Codes only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum WorktreeCommandError {
    /// No pull request with that id is stored.
    UnknownPr,
    /// The PR's repo has no local clone mapped.
    NotCloned,
    /// The configured root or layout is unusable.
    Layout,
    /// Something else already sits at the worktree path.
    PathTaken,
    /// No recorded worktree has that id.
    NotFound,
    /// Removal was asked for without confirmation (W2).
    NotConfirmed,
    /// The worktree has uncommitted or untracked files (W2).
    Dirty,
    /// The path is not a linked worktree of its clone under the root.
    NotLinked,
    /// The open was cancelled; partial directories are cleaned up (W9).
    Cancelled,
    /// git failed or is missing.
    Git,
    /// Reading or writing the local database failed.
    Database,
}

impl From<GitError> for WorktreeCommandError {
    fn from(e: GitError) -> Self {
        match e {
            GitError::UnknownPr(_) => Self::UnknownPr,
            GitError::NotCloned(_) => Self::NotCloned,
            GitError::Layout(_) => Self::Layout,
            GitError::PathTaken(_) => Self::PathTaken,
            GitError::Db(_) => Self::Database,
            GitError::GitMissing | GitError::NoOrigin(_) | GitError::Failed { .. } => Self::Git,
        }
    }
}

impl From<DbError> for WorktreeCommandError {
    fn from(_: DbError) -> Self {
        Self::Database
    }
}

impl From<rusqlite::Error> for WorktreeCommandError {
    fn from(_: rusqlite::Error) -> Self {
        Self::Database
    }
}

impl From<ProgressError> for WorktreeCommandError {
    fn from(e: ProgressError) -> Self {
        match e {
            ProgressError::Cancelled => Self::Cancelled,
            ProgressError::Worktree(w) => w.into(),
        }
    }
}

impl From<WorktreeError> for WorktreeCommandError {
    fn from(e: WorktreeError) -> Self {
        match e {
            WorktreeError::Dirty { .. } => Self::Dirty,
            WorktreeError::InvalidRoot
            | WorktreeError::InvalidPath
            | WorktreeError::OutsideRoot
            | WorktreeError::InsideMainTree => Self::Layout,
            WorktreeError::Exists => Self::PathTaken,
            WorktreeError::NotAWorktree => Self::NotLinked,
            WorktreeError::InvalidRef
            | WorktreeError::Spawn
            | WorktreeError::Io
            | WorktreeError::Git { .. } => Self::Git,
        }
    }
}

/// One recorded worktree as the UI shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct WorktreeInfo {
    pub id: i32,
    pub pr_id: Option<String>,
    pub path: String,
    pub branch: String,
    pub head_sha: String,
    pub created_at: String,
    /// The PR is merged or closed, so the worktree can be offered for cleanup (W6).
    pub pr_closed: bool,
    /// It sits in a folder Octoloco puts worktrees in, so it may be removed
    /// here; one the user made elsewhere is only listed (W16).
    pub managed: bool,
    /// The repo it belongs to, "org/name".
    pub repo: String,
    /// The account that syncs that repo's org recently contributed to it (S27).
    pub contributed: bool,
}

/// What a scan for worktrees found (W16).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct WorktreeScan {
    /// Cloned repos that were asked.
    pub clones: i32,
    /// Worktrees on disk, recorded before or not.
    pub found: i32,
    /// Of those, newly recorded.
    pub added: i32,
    /// Recorded worktrees that are gone from disk.
    pub removed: i32,
    /// Clones git could not be asked about.
    pub unreadable: i32,
}

/// Which step of opening a worktree a progress event reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum WorktreeStep {
    /// Fetching `pull/<n>/head` from origin.
    Fetching,
    /// `git worktree add` started; `path` is the target.
    Started,
    /// A progress line from git; `line` carries it.
    Line,
    /// The worktree exists; `path` is where.
    Done,
}

/// `worktree://progress`: real-time progress of one `open_worktree`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "worktree://progress")]
pub struct WorktreeProgress {
    pub pr_id: String,
    pub step: WorktreeStep,
    pub path: Option<String>,
    pub line: Option<String>,
}

/// Cancel flags of the opens (and clones) in flight, by key.
#[derive(Default)]
pub struct OpenCancels(Mutex<HashMap<String, Arc<AtomicBool>>>);

impl OpenCancels {
    /// A new flag under `key`, refused while one is there.
    pub(crate) fn claim(
        &self,
        key: String,
    ) -> Result<Arc<AtomicBool>, crate::commands::repos::RepoCommandError> {
        use crate::commands::repos::RepoCommandError as E;
        let mut m = self.0.lock().map_err(|_| E::CloneFailed)?;
        if m.contains_key(&key) {
            return Err(E::CloneRunning);
        }
        let flag = Arc::new(AtomicBool::new(false));
        m.insert(key, Arc::clone(&flag));
        Ok(flag)
    }
    pub(crate) fn remove(&self, key: &str) {
        if let Ok(mut m) = self.0.lock() {
            m.remove(key);
        }
    }
    pub(crate) fn get(&self, key: &str) -> Option<Arc<AtomicBool>> {
        self.0.lock().ok().and_then(|m| m.get(key).cloned())
    }
}

fn info(
    id: i64,
    pr_id: Option<String>,
    path: String,
    row: (String, String, String),
) -> WorktreeInfo {
    WorktreeInfo {
        id: i32::try_from(id).unwrap_or(i32::MAX),
        pr_id,
        path,
        branch: row.0,
        head_sha: row.1,
        created_at: row.2,
        pr_closed: false,
        managed: true,
        repo: String::new(),
        contributed: false,
    }
}

/// Where a worktree made by an older version lives: the configured root.
fn old_root(conn: &Connection) -> crate::db::DbResult<Option<PathBuf>> {
    let root = settings::load(conn)?.worktree_root;
    Ok(expand_root(&root, crate::platform::home_dir().as_deref()).ok())
}

/// Next to its clone, or an app-made one (by its branch) under the old root.
/// The root alone says nothing: it is the code folder, full of the user's own.
fn is_managed(w: &WorktreeInfo, clone: Option<&Path>, old_root: Option<&Path>) -> bool {
    let path = Path::new(&w.path);
    clone.is_some_and(|c| path.starts_with(worktrees_dir(c)))
        || (w.branch.starts_with(APP_BRANCHES) && old_root.is_some_and(|r| path.starts_with(r)))
}

/// Every live recorded worktree, oldest first.
pub fn list_worktrees_with(db: &Db) -> Result<Vec<WorktreeInfo>, WorktreeCommandError> {
    Ok(db.read(|c| {
        let old = old_root(c)?;
        let mut st = c.prepare(
            "SELECT w.id, w.pr_id, w.path, COALESCE(w.branch, ''), COALESCE(w.head_sha, ''), w.created_at,
                    COALESCE(p.closed_at IS NOT NULL OR p.merged_at IS NOT NULL, 0),
                    r.local_path, r.full_name, r.contributed
               FROM worktree w JOIN repo r ON r.id = w.repo_id LEFT JOIN pull_request p ON p.node_id = w.pr_id
              WHERE w.removed_at IS NULL ORDER BY w.id",
        )?;
        let rows = st.query_map([], |r| {
            let mut w = info(
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                (r.get(3)?, r.get(4)?, r.get(5)?),
            );
            w.pr_closed = r.get(6)?;
            w.repo = r.get(8)?;
            w.contributed = r.get(9)?;
            let clone: Option<String> = r.get(7)?;
            w.managed = is_managed(
                &w,
                clone.as_deref().filter(|p| !p.is_empty()).map(Path::new),
                old.as_deref(),
            );
            Ok(w)
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })?)
}

/// Asks every clone for its worktrees: records the ones made outside the
/// app, drops the ones that are gone and refreshes the rest (W5, W16). Only
/// reads on disk; git runs before the database is locked for writing.
pub fn scan_worktrees_with(db: &Db, now: &str) -> Result<WorktreeScan, WorktreeCommandError> {
    let clones = db.read(|c| Ok(mapped_clones(c)))??;
    let mut listed = Vec::new();
    let mut unreadable = 0;
    for (repo, clone) in &clones {
        match linked_worktrees(clone) {
            Ok(ls) => listed.extend(ls.into_iter().map(|l| (*repo, l))),
            Err(_) => unreadable += 1,
        }
    }
    let (added, removed) = db.write(|c| {
        Ok(adopt_worktrees(c, &listed, now)
            .and_then(|added| Ok((added, reconcile_worktrees(c, now)?.removed))))
    })??;
    let n = |v: usize| i32::try_from(v).unwrap_or(i32::MAX);
    Ok(WorktreeScan {
        clones: n(clones.len()),
        found: n(listed.len()),
        added: n(added),
        removed: n(removed),
        unreadable,
    })
}

struct PrInfo {
    repo_id: i64,
    number: i64,
    local_path: Option<String>,
}

fn load_pr(conn: &Connection, pr_id: &str) -> Result<PrInfo, WorktreeCommandError> {
    conn.query_row(
        "SELECT p.repo_id, p.number, r.local_path
           FROM pull_request p JOIN repo r ON r.id = p.repo_id
          WHERE p.node_id = ?1",
        [pr_id],
        |r| {
            Ok(PrInfo {
                repo_id: r.get(0)?,
                number: r.get(1)?,
                local_path: r.get(2)?,
            })
        },
    )
    .optional()?
    .ok_or(WorktreeCommandError::UnknownPr)
}

pub(super) fn existing(db: &Db, pr_id: &str) -> Result<Option<WorktreeInfo>, WorktreeCommandError> {
    let found = db.read(|c| {
        Ok(c.query_row(
            "SELECT w.id, w.path, COALESCE(w.branch, ''), COALESCE(w.head_sha, ''), w.created_at,
                    r.full_name, r.contributed
               FROM worktree w JOIN repo r ON r.id = w.repo_id
              WHERE w.pr_id = ?1 AND w.removed_at IS NULL ORDER BY w.id DESC LIMIT 1",
            [pr_id],
            |r| {
                let mut w = info(
                    r.get(0)?,
                    Some(pr_id.to_string()),
                    r.get(1)?,
                    (r.get(2)?, r.get(3)?, r.get(4)?),
                );
                w.repo = r.get(5)?;
                w.contributed = r.get(6)?;
                Ok(w)
            },
        )
        .optional()?)
    })?;
    Ok(found.filter(|w| Path::new(&w.path).is_dir()))
}

fn event(
    pr_id: &str,
    step: WorktreeStep,
    path: Option<&Path>,
    line: Option<String>,
) -> WorktreeProgress {
    WorktreeProgress {
        pr_id: pr_id.to_string(),
        step,
        path: path.map(|p| p.display().to_string()),
        line,
    }
}

/// Opens (or reuses) the worktree of PR `pr_id`: fetches `pull/<n>/head`,
/// adds the worktree under the configured root and layout, records it, and
/// returns it. `on_event` sees each step; when `cancel` is set the partial
/// directory is removed and `Cancelled` is returned.
pub fn open_worktree_with(
    db: &Db,
    pr_id: &str,
    now: &str,
    cancel: &AtomicBool,
    mut on_event: impl FnMut(WorktreeProgress),
) -> Result<WorktreeInfo, WorktreeCommandError> {
    if let Some(w) = existing(db, pr_id)? {
        on_event(event(
            pr_id,
            WorktreeStep::Done,
            Some(Path::new(&w.path)),
            None,
        ));
        return Ok(w);
    }
    let pr = db.read(|c| Ok(load_pr(c, pr_id)))??;
    let clone = pr
        .local_path
        .as_deref()
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .ok_or(WorktreeCommandError::NotCloned)?;
    // Worktrees sit next to the clone: <repo>.worktrees/pr-<n>.
    let root = worktrees_dir(&clone);
    let rel = PathBuf::from(format!("pr-{}", pr.number));
    let path = root.join(&rel);
    if path.exists() {
        return Err(WorktreeCommandError::PathTaken);
    }
    std::fs::create_dir_all(&root).map_err(|_| WorktreeCommandError::Layout)?;
    let rel = rel.as_path();

    let branch = pr_branch(pr.number);
    on_event(event(pr_id, WorktreeStep::Fetching, None, None));
    git(&clone, &["worktree", "prune"])?;
    if let Some(kept) = fetch_pr_branch(&clone, pr.number)? {
        let line = format!("Your own commits from last time are kept on {kept}");
        on_event(event(pr_id, WorktreeStep::Line, None, Some(line)));
    }
    if cancel.load(Ordering::SeqCst) {
        return Err(WorktreeCommandError::Cancelled);
    }
    let made =
        create_worktree_streaming(&Git::system(), &clone, &root, rel, &branch, cancel, |p| {
            on_event(match p {
                Progress::Started { path } => {
                    event(pr_id, WorktreeStep::Started, Some(&path), None)
                }
                Progress::Line(l) => event(pr_id, WorktreeStep::Line, None, Some(l)),
                // `Done` is sent below, once the worktree is on its branch and recorded.
                Progress::Done { .. } => return,
            });
        })?;
    // The streamed add is detached; put it on the PR branch, like open_in_worktree.
    let made_s = made.to_string_lossy().into_owned();
    if let Err(e) = git(&made, &["checkout", "-q", &branch]) {
        let _ = git(&clone, &["worktree", "remove", "--force", &made_s]);
        return Err(e.into());
    }
    let head = git(&made, &["rev-parse", "HEAD"])?.trim().to_string();
    let made = crate::platform::plain_path(std::fs::canonicalize(&made).unwrap_or(made));
    let path_s = made.to_string_lossy().into_owned();
    db.write(|c| {
        Ok(c.query_row(
            "INSERT INTO worktree (repo_id, pr_id, path, branch, head_sha, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(path) DO UPDATE SET
               repo_id = excluded.repo_id, pr_id = excluded.pr_id, branch = excluded.branch,
               head_sha = excluded.head_sha, created_at = excluded.created_at, removed_at = NULL
             RETURNING id",
            params![pr.repo_id, pr_id, path_s, branch, head, now],
            |r| r.get::<_, i64>(0),
        )?)
    })?;
    on_event(event(pr_id, WorktreeStep::Done, Some(&made), None));
    existing(db, pr_id)?.ok_or(WorktreeCommandError::NotFound)
}

/// Removes recorded worktree `id`. Refused with `NotConfirmed` unless
/// `confirmed`, and with `Dirty` when git finds uncommitted or untracked
/// files; either way nothing changes. A clean one is removed and its row
/// soft-deleted at `now`.
pub fn remove_worktree_with(
    db: &Db,
    id: i32,
    confirmed: bool,
    now: &str,
) -> Result<(), WorktreeCommandError> {
    if !confirmed {
        return Err(WorktreeCommandError::NotConfirmed);
    }
    let (row, root) = db.read(|c| {
        let row: Option<(String, Option<String>)> = c
            .query_row(
                "SELECT w.path, r.local_path FROM worktree w JOIN repo r ON r.id = w.repo_id
                  WHERE w.id = ?1 AND w.removed_at IS NULL",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok((row, settings::load(c)?.worktree_root))
    })?;
    let (path, clone) = row.ok_or(WorktreeCommandError::NotFound)?;
    let clone = clone
        .filter(|p| !p.is_empty())
        .ok_or(WorktreeCommandError::NotCloned)?;
    // A worktree made next to its clone is contained by <clone>.worktrees; one made
    // by an older version lives under the configured root.
    let next_to_clone = worktrees_dir(Path::new(&clone));
    let root = if Path::new(&path).starts_with(&next_to_clone) {
        next_to_clone
    } else {
        let home = crate::platform::home_dir();
        expand_root(&root, home.as_deref())?
    };
    git_remove_worktree(&Git::system(), Path::new(&clone), &root, Path::new(&path))?;
    db.write(|c| {
        c.execute(
            "UPDATE worktree SET removed_at = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        Ok(())
    })?;
    Ok(())
}

/// Every recorded worktree that still exists.
#[tauri::command]
#[specta::specta]
pub fn list_worktrees(db: State<'_, Arc<Db>>) -> Result<Vec<WorktreeInfo>, WorktreeCommandError> {
    list_worktrees_with(&db)
}

/// Finds clones and their worktrees on disk, off the main thread, so
/// worktrees made outside the app are listed too.
#[tauri::command]
#[specta::specta]
pub async fn scan_worktrees(db: State<'_, Arc<Db>>) -> Result<WorktreeScan, WorktreeCommandError> {
    let db = Arc::clone(&db);
    tauri::async_runtime::spawn_blocking(move || {
        // Best effort: the clones known from before are still asked.
        let _ = crate::commands::clones::scan_clones_with(&db, &[]);
        scan_worktrees_with(&db, &crate::db::writers::now_iso())
    })
    .await
    .map_err(|_| WorktreeCommandError::Git)?
}

/// Opens PR `pr_id`'s worktree, emitting `worktree://progress`.
#[tauri::command]
#[specta::specta]
pub async fn open_worktree(
    app: AppHandle,
    db: State<'_, Arc<Db>>,
    cancels: State<'_, OpenCancels>,
    pr_id: String,
) -> Result<WorktreeInfo, WorktreeCommandError> {
    let flag = Arc::new(AtomicBool::new(false));
    cancels
        .0
        .lock()
        .map_err(|_| WorktreeCommandError::Git)?
        .insert(pr_id.clone(), Arc::clone(&flag));
    let db = Arc::clone(&db);
    let id = pr_id.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        open_worktree_with(&db, &id, &crate::db::writers::now_iso(), &flag, |e| {
            let _ = e.emit(&app);
        })
    })
    .await
    .map_err(|_| WorktreeCommandError::Git)?;
    if let Ok(mut m) = cancels.0.lock() {
        m.remove(&pr_id);
    }
    result
}

/// Cancels the open in flight for `pr_id` (Esc, W9); no-op when none.
#[tauri::command]
#[specta::specta]
pub fn cancel_open_worktree(cancels: State<'_, OpenCancels>, pr_id: String) {
    if let Ok(m) = cancels.0.lock()
        && let Some(flag) = m.get(&pr_id)
    {
        flag.store(true, Ordering::SeqCst);
    }
}

/// Removes recorded worktree `id`; `confirmed` must be true (W2).
#[tauri::command]
#[specta::specta]
pub async fn remove_worktree(
    db: State<'_, Arc<Db>>,
    id: i32,
    confirmed: bool,
) -> Result<(), WorktreeCommandError> {
    let db = Arc::clone(&db);
    tauri::async_runtime::spawn_blocking(move || {
        remove_worktree_with(&db, id, confirmed, &crate::db::writers::now_iso())
    })
    .await
    .map_err(|_| WorktreeCommandError::Git)?
}

/// Why `launch_worktree` failed. Codes only: never the command or path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum LaunchError {
    /// The configured editor or terminal command is empty; nothing ran.
    EmptyCommand,
    /// The command or path holds control characters; nothing ran.
    InvalidCommand,
    /// The program could not be started.
    SpawnFailed,
    /// Reading the saved settings failed.
    Database,
}

/// Starts a program without waiting for it; the seam tests fake.
pub trait Spawner {
    fn spawn(&self, program: &str, args: &[String]) -> Result<(), LaunchError>;
}

/// The app's spawner: a detached child process with no stdio.
pub struct SystemSpawner;

impl Spawner for SystemSpawner {
    fn spawn(&self, program: &str, args: &[String]) -> Result<(), LaunchError> {
        let mut child = std::process::Command::new(crate::platform::resolve_program(program))
            .args(args)
            .envs(crate::platform::tool_path().map(|p| ("PATH", p)))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|_| LaunchError::SpawnFailed)?;
        // Reap it when it exits, without blocking the command.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
}

/// Runs the saved editor or terminal command with `path` as its last
/// argument. The command text comes from settings, never from the caller;
/// an empty one returns `EmptyCommand` and runs nothing.
pub fn launch_worktree_with(
    db: &Db,
    path: &str,
    target: ConfiguredCommand,
    spawner: &dyn Spawner,
) -> Result<(), LaunchError> {
    let saved = get_settings_with(db).map_err(|_| LaunchError::Database)?;
    let command = match target {
        ConfiguredCommand::Editor => saved.editor,
        ConfiguredCommand::Terminal => saved.terminal,
    };
    let mut words = crate::platform::split_command(&command).into_iter();
    let program = words.next().ok_or(LaunchError::EmptyCommand)?;
    if path.is_empty() || path.chars().any(char::is_control) {
        return Err(LaunchError::InvalidCommand);
    }
    let mut args: Vec<String> = words.collect();
    args.push(path.to_string());
    spawner.spawn(&program, &args)
}

/// Opens worktree `path` in the configured editor or terminal.
#[tauri::command]
#[specta::specta]
pub fn launch_worktree(
    db: State<'_, Arc<Db>>,
    path: String,
    target: ConfiguredCommand,
) -> Result<(), LaunchError> {
    launch_worktree_with(&db, &path, target, &SystemSpawner)
}

#[cfg(test)]
#[path = "worktree_tests.rs"]
mod worktree_tests;

#[cfg(test)]
mod cancel_claim_tests {
    use super::OpenCancels;
    use crate::commands::repos::RepoCommandError;

    #[test]
    fn a_running_clone_cannot_be_claimed_twice() {
        let c = OpenCancels::default();
        assert!(c.claim("clone:1".into()).is_ok());
        assert_eq!(
            c.claim("clone:1".into()).err(),
            Some(RepoCommandError::CloneRunning)
        );
        c.remove("clone:1");
        assert!(c.claim("clone:1".into()).is_ok());
    }
}
