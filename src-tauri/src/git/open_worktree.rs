//! `open_in_worktree` (W4): fetch `pull/<n>/head` into the PR's local
//! branch `octoloco/pr-<n>` in the mapped clone, `git worktree add` it at
//! the path `worktree_layout` gives under `worktree_root`, and record it in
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
use crate::settings;

/// A recorded worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    pub id: i64,
    pub path: PathBuf,
    pub branch: String,
    pub head_sha: String,
}

/// The local branch a PR's worktree checks out.
pub fn pr_branch(number: i64) -> String {
    format!("octoloco/pr-{number}")
}

/// A GitHub org or repo name: safe as one path component.
fn name_ok(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// `~` or `~/x` expanded against `home`; the result must be absolute.
pub fn expand_root(root: &str, home: Option<&Path>) -> Result<PathBuf, GitError> {
    let p = match root.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => {
            let home = home.ok_or_else(|| GitError::Layout("no home directory for ~".into()))?;
            home.join(rest.trim_start_matches('/'))
        }
        _ => PathBuf::from(root),
    };
    if !p.is_absolute() {
        return Err(GitError::Layout(format!("root {root:?} is not absolute")));
    }
    Ok(p)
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

struct PrRow {
    repo_id: i64,
    number: i64,
    repo: String,
    org: String,
    full_name: String,
    local_path: Option<String>,
}

fn load_pr(conn: &Connection, pr_id: &str) -> Result<PrRow, GitError> {
    conn.query_row(
        "SELECT p.repo_id, p.number, r.name, o.login, r.full_name, r.local_path
           FROM pull_request p JOIN repo r ON r.id = p.repo_id JOIN org o ON o.id = r.org_id
          WHERE p.node_id = ?1",
        [pr_id],
        |r| {
            Ok(PrRow {
                repo_id: r.get(0)?,
                number: r.get(1)?,
                repo: r.get(2)?,
                org: r.get(3)?,
                full_name: r.get(4)?,
                local_path: r.get(5)?,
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
    let s = settings::load(conn)?;
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let root = expand_root(&s.worktree_root, home.as_deref())?;
    let path = render_layout(&s.worktree_layout, &root, &pr.org, &pr.repo, pr.number)?;
    if path.exists() {
        return Err(GitError::PathTaken(path.display().to_string()));
    }

    let branch = pr_branch(pr.number);
    let refspec = format!("+refs/pull/{}/head:refs/heads/{branch}", pr.number);
    // A worktree whose directory was deleted by hand still holds the branch
    // in git's bookkeeping; prune drops only such missing entries.
    git(&clone, &["worktree", "prune"])?;
    git(&clone, &["fetch", "--no-tags", "origin", &refspec])?;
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
    let path = std::fs::canonicalize(&path).unwrap_or(path);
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
