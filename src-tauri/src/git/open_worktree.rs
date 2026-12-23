//! `open_in_worktree` (W4): fetch `pull/<n>/head` into the PR's local
//! branch `octoloco/pr-<n>` in the mapped clone, `git worktree add` it at
//! `<clone>.worktrees/pr-<n>` next to the clone, and record it in
//! the `worktree` table. The clone's own working tree is never touched
//! (W1): fetch only writes refs, and the worktree lives under the root.
//!
//! Layout placeholders: `{root}`, `{org}`, `{repo}`, `{number}`. Anything
//! else in braces is refused, and the rendered path must stay strictly
//! inside the root (no `.` or `..` components). `~` in the root is the
//! user's home.

use std::path::{Component, Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};

use super::cmd::{GitError, git};
pub use super::worktree::expand_root;

/// A recorded worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    pub id: i64,
    pub path: PathBuf,
    pub branch: String,
    pub head_sha: String,
}

/// What every branch the app makes starts with.
pub const APP_BRANCHES: &str = "octoloco/pr-";

/// The local branch a PR's worktree checks out.
pub fn pr_branch(number: i64) -> String {
    format!("{APP_BRANCHES}{number}")
}

/// Fetches PR `number`'s head into its local branch ([`pr_branch`]), which must
/// not be checked out. Commits of the user's own on that branch (made in an
/// earlier worktree and never pushed) are not lost: they are kept on a new
/// branch, whose name is returned.
///
/// `refs/octoloco/pull/<n>` remembers the head fetched last, so commits the
/// author replaced by a force push are not taken for the user's.
pub fn fetch_pr_branch(clone: &Path, number: i64) -> Result<Option<String>, GitError> {
    let branch = pr_branch(number);
    let seen = format!("refs/octoloco/pull/{number}");
    let tip_of = |r: &str| {
        git(clone, &["rev-parse", "--verify", "-q", r])
            .ok()
            .map(|s| s.trim().to_string())
    };
    let within =
        |old: &str, new: &str| git(clone, &["merge-base", "--is-ancestor", old, new]).is_ok();
    let tip = tip_of(&format!("refs/heads/{branch}"));
    let before = tip_of(&seen);
    let refspec = format!("+refs/pull/{number}/head:{seen}");
    git(clone, &["fetch", "--no-tags", "origin", &refspec])?;
    let mut kept = None;
    if let Some(tip) = tip
        && !within(&tip, &seen)
        && !before.is_some_and(|b| within(&tip, &b))
    {
        let name = format!("{branch}-kept-{}", tip.get(..8).unwrap_or(&tip));
        git(clone, &["branch", "-f", "--no-track", &name, &tip])?;
        kept = Some(name);
    }
    git(clone, &["branch", "-f", "--no-track", &branch, &seen])?;
    Ok(kept)
}

/// The folder that holds a clone's worktrees: the clone's folder name plus
/// `.worktrees`, next to the clone (`<root>/<org>/<repo>.worktrees`).
pub fn worktrees_dir(clone: &Path) -> PathBuf {
    let mut s = clone.components().as_path().as_os_str().to_owned();
    s.push(".worktrees");
    PathBuf::from(s)
}

/// Where PR `number`'s worktree goes: `<repo>.worktrees/pr-<number>`.
pub fn worktree_path(clone: &Path, number: i64) -> PathBuf {
    worktrees_dir(clone).join(format!("pr-{number}"))
}

/// A GitHub org or repo name: safe as one path component.
pub(crate) fn name_ok(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Renders `layout` for one PR and checks it stays inside `root`.
pub fn render_layout(
    layout: &str,
    root: &Path,
    org: &str,
    repo: &str,
    number: i64,
) -> Result<PathBuf, GitError> {
    for (what, v) in [("org", org), ("repo", repo)] {
        if !name_ok(v) {
            return Err(GitError::Layout(format!(
                "{what} name {v:?} is not a plain name"
            )));
        }
    }
    let root_s = root
        .to_str()
        .ok_or_else(|| GitError::Layout("root is not UTF-8".into()))?;
    let out = layout
        .replace("{root}", root_s)
        .replace("{org}", org)
        .replace("{repo}", repo)
        .replace("{number}", &number.to_string());
    if out.split('/').any(|seg| seg == "." || seg == "..") {
        return Err(GitError::Layout(format!("{out:?} has a . or .. segment")));
    }
    if out.contains('{') || out.contains('}') {
        return Err(GitError::Layout(format!(
            "unknown placeholder in {layout:?}"
        )));
    }
    let path = PathBuf::from(&out);
    let inside = path
        .strip_prefix(root)
        .ok()
        .filter(|rest| {
            rest.components().next().is_some()
                && rest.components().all(|c| matches!(c, Component::Normal(_)))
        })
        .is_some();
    if !path.is_absolute() || !inside {
        return Err(GitError::Layout(format!(
            "{out:?} is not inside {root_s:?}"
        )));
    }
    Ok(path)
}

pub(super) struct PrRow {
    pub(super) repo_id: i64,
    pub(super) number: i64,
    pub(super) full_name: String,
    pub(super) local_path: Option<String>,
}

pub(super) fn load_pr(conn: &Connection, pr_id: &str) -> Result<PrRow, GitError> {
    conn.query_row(
        "SELECT p.repo_id, p.number, r.full_name, r.local_path
           FROM pull_request p JOIN repo r ON r.id = p.repo_id
          WHERE p.node_id = ?1",
        [pr_id],
        |r| {
            Ok(PrRow {
                repo_id: r.get(0)?,
                number: r.get(1)?,
                full_name: r.get(2)?,
                local_path: r.get(3)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| GitError::UnknownPr(pr_id.to_string()))
}

/// The PR's live recorded worktree, if its directory still exists.
fn existing(conn: &Connection, pr_id: &str) -> Result<Option<Worktree>, GitError> {
    let row: Option<(i64, String, Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT id, path, branch, head_sha FROM worktree
              WHERE pr_id = ?1 AND removed_at IS NULL ORDER BY id DESC LIMIT 1",
            [pr_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    Ok(row
        .filter(|(_, p, _, _)| Path::new(p).is_dir())
        .map(|(id, p, b, h)| Worktree {
            id,
            path: p.into(),
            branch: b.unwrap_or_default(),
            head_sha: h.unwrap_or_default(),
        }))
}

/// Opens (or reuses) the worktree for PR `pr_id`; `now` is the
/// `created_at` timestamp to record.
pub fn open_in_worktree(conn: &Connection, pr_id: &str, now: &str) -> Result<Worktree, GitError> {
    if let Some(w) = existing(conn, pr_id)? {
        return Ok(w);
    }
    let pr = load_pr(conn, pr_id)?;
    let clone = pr
        .local_path
        .as_deref()
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| GitError::NotCloned(pr.full_name.clone()))?;
    let path = worktree_path(&clone, pr.number);
    if path.exists() {
        return Err(GitError::PathTaken(path.display().to_string()));
    }

    let branch = pr_branch(pr.number);
    // A worktree whose directory was deleted by hand still holds the branch
    // in git's bookkeeping; prune drops only such missing entries.
    git(&clone, &["worktree", "prune"])?;
    fetch_pr_branch(&clone, pr.number)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| GitError::Layout(e.to_string()))?;
    }
    let path_s = path
        .to_str()
        .ok_or_else(|| GitError::Layout("path is not UTF-8".into()))?;
    git(&clone, &["worktree", "add", path_s, &branch])?;
    let head = git(&path, &["rev-parse", "HEAD"])?.trim().to_string();
    // Record the path git itself reports (symlinks resolved), so reconcile
    // compares like with like.
    let path = crate::platform::plain_path(std::fs::canonicalize(&path).unwrap_or(path));
    let path_s = path.to_string_lossy().into_owned();

    let id = conn.query_row(
        "INSERT INTO worktree (repo_id, pr_id, path, branch, head_sha, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(path) DO UPDATE SET
           repo_id = excluded.repo_id, pr_id = excluded.pr_id, branch = excluded.branch,
           head_sha = excluded.head_sha, created_at = excluded.created_at, removed_at = NULL
         RETURNING id",
        params![pr.repo_id, pr_id, path_s, branch, head, now],
        |r| r.get(0),
    )?;
    Ok(Worktree {
        id,
        path,
        branch,
        head_sha: head,
    })
}
