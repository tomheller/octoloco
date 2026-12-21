//! Worktree manager core (W1, W2, W7): create a PR worktree under the
//! central worktree root and remove one only after a clean-status check.
//!
//! `git` is always spawned with an argument array (never a shell, never a
//! string), every user-influenced value goes after `--`, and the variables
//! that would point git at another repository or work tree are removed from
//! the child. Worktrees are created detached, so the main clone gains no
//! branch and its working tree is never touched: only its `.git` records
//! the new worktree.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Output};

/// Why a worktree operation was refused or failed. Carries no git output.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorktreeError {
    #[error("the worktree root must be an absolute path or start with ~/")]
    InvalidRoot,
    #[error("the worktree path must be relative to the root, without `..`")]
    InvalidPath,
    #[error("the git ref is not acceptable")]
    InvalidRef,
    #[error("the path is not under the worktree root")]
    OutsideRoot,
    #[error("the worktree would be inside the main clone's working tree")]
    InsideMainTree,
    #[error("something already exists at the worktree path")]
    Exists,
    #[error("the path is not a linked worktree of this clone")]
    NotAWorktree,
    #[error("the worktree has {modified} uncommitted and {untracked} untracked file(s)")]
    Dirty { modified: usize, untracked: usize },
    #[error("git could not be run")]
    Spawn,
    #[error("filesystem error")]
    Io,
    #[error("git {op} failed")]
    Git { op: &'static str },
}

pub type WorktreeResult<T> = Result<T, WorktreeError>;

/// Variables that would make git act on a repository, index or work tree
/// other than the one named with `-C`. Removed from every child.
pub const SCRUBBED_ENV: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_NAMESPACE",
    "GIT_PREFIX",
    "GIT_CEILING_DIRECTORIES",
    "GIT_DISCOVERY_ACROSS_FILESYSTEM",
];

/// How `git` is spawned. [`Git::system`] uses the user's git and config;
/// tests add variables (e.g. to ignore the global config).
#[derive(Debug, Clone)]
pub struct Git {
    program: OsString,
    extra_env: Vec<(OsString, OsString)>,
}

impl Default for Git {
    fn default() -> Self {
        Self::system()
    }
}

impl Git {
    /// `git` from PATH with the user's own configuration.
    pub fn system() -> Self {
        Self {
            program: "git".into(),
            extra_env: Vec::new(),
        }
    }

    /// Adds a variable to every child (tests use it to isolate config).
    pub fn with_env(mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.extra_env.push((key.into(), value.into()));
        self
    }

    /// `git -C <dir> <args...>` as an argument array.
    pub fn command(&self, dir: &Path, args: &[&std::ffi::OsStr]) -> Command {
        let mut cmd = Command::new(&self.program);
        cmd.arg("-C").arg(dir).args(args);
        for k in SCRUBBED_ENV {
            cmd.env_remove(k);
        }
        cmd.env("GIT_TERMINAL_PROMPT", "0");
        cmd.envs(crate::platform::tool_path().map(|p| ("PATH", p)));
        cmd.envs(self.extra_env.iter().map(|(k, v)| (k, v)));
        crate::platform::hide_window(&mut cmd);
        cmd
    }

    pub(crate) fn run(
        &self,
        dir: &Path,
        op: &'static str,
        args: &[&std::ffi::OsStr],
    ) -> WorktreeResult<Output> {
        let out = self
            .command(dir, args)
            .output()
            .map_err(|_| WorktreeError::Spawn)?;
        if out.status.success() {
            Ok(out)
        } else {
            Err(WorktreeError::Git { op })
        }
    }
}

/// Expands the configured worktree root (`~/worktrees` by default): a
/// leading `~` or `~/` is the user's home; anything else must already be
/// absolute. `~user`, relative paths and `..` are refused.
pub fn expand_root(root: &str, home: Option<&Path>) -> WorktreeResult<PathBuf> {
    let path = if root == "~" {
        home.ok_or(WorktreeError::InvalidRoot)?.to_path_buf()
    } else if let Some(rest) = crate::platform::tilde_rest(root) {
        home.ok_or(WorktreeError::InvalidRoot)?.join(rest)
    } else {
        PathBuf::from(root)
    };
    if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
        return Err(WorktreeError::InvalidRoot);
    }
    Ok(path)
}

/// `rel` may only name a path below the root: plain components, no `..`,
/// no root or prefix, not empty.
fn check_relative(rel: &Path) -> WorktreeResult<()> {
    let mut n = 0;
    for c in rel.components() {
        match c {
            Component::Normal(_) => n += 1,
            Component::CurDir => {}
            _ => return Err(WorktreeError::InvalidPath),
        }
    }
    if n == 0 {
        return Err(WorktreeError::InvalidPath);
    }
    Ok(())
}

/// A ref may not be empty, look like an option, or carry whitespace or
/// control characters; git itself validates the rest.
fn check_ref(r: &str) -> WorktreeResult<()> {
    if r.is_empty()
        || r.starts_with('-')
        || r.len() > 255
        || r.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(WorktreeError::InvalidRef);
    }
    Ok(())
}

/// The path with symlinks resolved, in the plain form git accepts (on Windows
/// `canonicalize` returns a `\\?\` verbatim path, which `git worktree add` refuses).
fn canonical(p: &Path) -> WorktreeResult<PathBuf> {
    p.canonicalize()
        .map(crate::platform::plain_path)
        .map_err(|_| WorktreeError::Io)
}

/// The clone's main working tree, canonical.
fn main_tree(git: &Git, clone: &Path) -> WorktreeResult<PathBuf> {
    let out = git.run(
        clone,
        "rev-parse",
        &["rev-parse".as_ref(), "--show-toplevel".as_ref()],
    )?;
    let top = String::from_utf8(out.stdout).map_err(|_| WorktreeError::Git { op: "rev-parse" })?;
    canonical(Path::new(top.trim_end_matches(['\n', '\r'])))
}

/// Every worktree `git worktree list` reports for `clone`, main first.
fn list_worktrees(git: &Git, clone: &Path) -> WorktreeResult<Vec<PathBuf>> {
    let out = git.run(
        clone,
        "worktree list",
        &[
            "worktree".as_ref(),
            "list".as_ref(),
            "--porcelain".as_ref(),
            "-z".as_ref(),
        ],
    )?;
    Ok(out
        .stdout
        .split(|&b| b == 0)
        .filter_map(|field| field.strip_prefix(b"worktree "))
        .map(|p| PathBuf::from(String::from_utf8_lossy(p).into_owned()))
        .collect())
}

/// Creates a detached worktree of `git_ref` at `root/rel` and returns its
/// path. The root is created if missing. Refuses (before running any git
/// command that writes) a bad root, a `rel` that escapes the root, a ref
/// that looks like an option, an existing target, and a target inside the
/// clone's main working tree.
pub(crate) fn prepare_target(
    git: &Git,
    clone: &Path,
    root: &Path,
    rel: &Path,
    git_ref: &str,
) -> WorktreeResult<PathBuf> {
    if !root.is_absolute() || root.components().any(|c| c == Component::ParentDir) {
        return Err(WorktreeError::InvalidRoot);
    }
    check_relative(rel)?;
    check_ref(git_ref)?;
    let main = main_tree(git, clone)?;
    // The root may not exist yet; check the nearest existing ancestor too.
    let root_probe = root
        .ancestors()
        .find(|a| a.exists())
        .map(canonical)
        .transpose()?
        .unwrap_or_default();
    if root_probe.starts_with(&main) {
        return Err(WorktreeError::InsideMainTree);
    }
    let target = root.join(rel);
    if target.symlink_metadata().is_ok() {
        return Err(WorktreeError::Exists);
    }
    std::fs::create_dir_all(root).map_err(|_| WorktreeError::Io)?;
    let root_c = canonical(root)?;
    if root_c.starts_with(&main) {
        return Err(WorktreeError::InsideMainTree);
    }
    let target = root_c.join(rel);
    if target.symlink_metadata().is_ok() {
        return Err(WorktreeError::Exists);
    }
    if let Some(parent) = target.parent() {
        // A symlinked component could lead out of the root: check the
        // deepest existing ancestor before creating any directory.
        let existing = parent
            .ancestors()
            .find(|a| a.symlink_metadata().is_ok())
            .ok_or(WorktreeError::Io)?;
        if !canonical(existing)?.starts_with(&root_c) {
            return Err(WorktreeError::OutsideRoot);
        }
        std::fs::create_dir_all(parent).map_err(|_| WorktreeError::Io)?;
        // A symlinked parent could lead out of the root.
        if !canonical(parent)?.starts_with(&root_c) {
            return Err(WorktreeError::OutsideRoot);
        }
    }
    Ok(target)
}

/// See [`prepare_target`]; then runs `git worktree add --detach`.
pub fn create_worktree(
    git: &Git,
    clone: &Path,
    root: &Path,
    rel: &Path,
    git_ref: &str,
) -> WorktreeResult<PathBuf> {
    let target = prepare_target(git, clone, root, rel, git_ref)?;
    git.run(
        clone,
        "worktree add",
        &[
            "worktree".as_ref(),
            "add".as_ref(),
            "--detach".as_ref(),
            "--".as_ref(),
            target.as_os_str(),
            git_ref.as_ref(),
        ],
    )?;
    Ok(target)
}

/// Counts of changed tracked files and untracked (not ignored) files.
fn dirty_counts(git: &Git, worktree: &Path) -> WorktreeResult<(usize, usize)> {
    let out = git.run(
        worktree,
        "status",
        &[
            "status".as_ref(),
            "--porcelain=v1".as_ref(),
            "-z".as_ref(),
            "--untracked-files=all".as_ref(),
        ],
    )?;
    let (mut modified, mut untracked) = (0, 0);
    let mut fields = out.stdout.split(|&b| b == 0).filter(|f| !f.is_empty());
    while let Some(entry) = fields.next() {
        if entry.starts_with(b"??") {
            untracked += 1;
        } else {
            modified += 1;
            // A rename or copy carries its source path as the next field.
            if matches!(entry.first(), Some(b'R' | b'C')) {
                fields.next();
            }
        }
    }
    Ok((modified, untracked))
}

/// Removes the linked worktree at `path`, which must be under `root` and
/// registered with `clone` (never the main working tree). Refuses with
/// [`WorktreeError::Dirty`] when it has uncommitted changes or untracked
/// files, leaving everything in place. `git worktree remove` runs without
/// `--force`, so git re-checks cleanliness itself.
pub fn remove_worktree(git: &Git, clone: &Path, root: &Path, path: &Path) -> WorktreeResult<()> {
    let root_c = canonical(root)?;
    let path_c = canonical(path).map_err(|_| WorktreeError::NotAWorktree)?;
    if path_c == root_c || !path_c.starts_with(&root_c) {
        return Err(WorktreeError::OutsideRoot);
    }
    let main = main_tree(git, clone)?;
    if path_c.starts_with(&main) {
        return Err(WorktreeError::InsideMainTree);
    }
    let linked = list_worktrees(git, clone)?
        .into_iter()
        .skip(1)
        .filter_map(|p| p.canonicalize().ok().map(crate::platform::plain_path))
        .any(|p| p == path_c);
    if !linked {
        return Err(WorktreeError::NotAWorktree);
    }
    let (modified, untracked) = dirty_counts(git, &path_c)?;
    if modified + untracked > 0 {
        return Err(WorktreeError::Dirty {
            modified,
            untracked,
        });
    }
    git.run(
        clone,
        "worktree remove",
        &[
            "worktree".as_ref(),
            "remove".as_ref(),
            "--".as_ref(),
            path_c.as_os_str(),
        ],
    )?;
    Ok(())
}

#[cfg(test)]
#[path = "worktree_tests.rs"]
mod worktree_tests;
