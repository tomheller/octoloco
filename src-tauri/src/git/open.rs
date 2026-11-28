//! `open_worktree` (W8): the confirmation plan shown before a PR worktree
//! is opened: where it will live, the fetch of `origin` that precedes it,
//! and what is launched afterwards (the editor unless told otherwise).
//! Building the plan writes nothing; it only reads the repo's remotes.

use std::path::{Path, PathBuf};

use rusqlite::Connection;

use super::cmd::{GitError, git};
use super::open_worktree::{expand_root, load_pr, pr_branch, render_layout};
use crate::settings;

/// What is launched once the worktree exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LaunchAction {
    #[default]
    Editor,
    Terminal,
}

/// The origin fetch that runs before the worktree is added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchStep {
    pub remote: String,
    pub refspec: String,
}

/// What opening a PR's worktree will do, for the user to confirm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenPlan {
    pub path: PathBuf,
    pub fetch: FetchStep,
    pub launch: LaunchAction,
}

/// Plans opening PR `pr_id`; `launch` defaults to the editor. A repo
/// without an `origin` remote returns [`GitError::NoOrigin`].
pub fn open_worktree(
    conn: &Connection,
    pr_id: &str,
    launch: Option<LaunchAction>,
) -> Result<OpenPlan, GitError> {
    let pr = load_pr(conn, pr_id)?;
    let clone = pr
        .local_path
        .as_deref()
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| GitError::NotCloned(pr.full_name.clone()))?;
    require_origin(&clone, &pr.full_name)?;
    let s = settings::load(conn)?;
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let root = expand_root(&s.worktree_root, home.as_deref())
        .map_err(|e| GitError::Layout(format!("root {:?}: {e}", s.worktree_root)))?;
    let path = render_layout(&s.worktree_layout, &root, &pr.org, &pr.repo, pr.number)?;
    let branch = pr_branch(pr.number);
    Ok(OpenPlan {
        path,
        fetch: FetchStep {
            remote: "origin".into(),
            refspec: format!("+refs/pull/{}/head:refs/heads/{branch}", pr.number),
        },
        launch: launch.unwrap_or_default(),
    })
}

fn require_origin(clone: &Path, full_name: &str) -> Result<(), GitError> {
    let remotes = git(clone, &["remote"])?;
    if remotes.lines().any(|r| r == "origin") {
        Ok(())
    } else {
        Err(GitError::NoOrigin(full_name.to_string()))
    }
}
