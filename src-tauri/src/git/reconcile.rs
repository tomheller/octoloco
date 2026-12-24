//! Startup reconciliation (W5): every mapped clone that has `worktree`
//! rows is asked for `git worktree list --porcelain`, and the rows follow
//! what git reports:
//!
//! * a live row whose path git lists (and does not call prunable) gets the
//!   listed HEAD and branch;
//! * a live row whose path git does not list, or lists as prunable (its
//!   directory is gone), is soft-deleted (`removed_at = now`);
//! * a removed row whose path git lists again is revived.
//!
//! Nothing on disk is changed. A clone git cannot read (moved, deleted)
//! leaves its rows untouched and is reported, so a missing disk never
//! wipes the table. Worktrees git lists that no row records are left alone
//! here; [`adopt_worktrees`] records them when the user's Worktrees view
//! looks for them (W16). It only ever adds rows.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};

use super::cmd::{GitError, git};
use super::open_worktree::APP_BRANCHES;

/// One entry of `git worktree list --porcelain`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Listed {
    pub path: PathBuf,
    pub head: Option<String>,
    /// The short branch name (`refs/heads/` stripped); `None` if detached.
    pub branch: Option<String>,
    pub bare: bool,
    pub prunable: bool,
}

/// What a reconcile run did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReconcileReport {
    /// Rows git still lists, refreshed in place.
    pub kept: usize,
    /// Live rows marked removed.
    pub removed: usize,
    /// Removed rows git lists again.
    pub revived: usize,
    /// Clones git could not list: (repo full name, error).
    pub failed: Vec<(String, GitError)>,
}

/// Parses `git worktree list --porcelain`: blank-line separated records of
/// `worktree <path>`, `HEAD <sha>`, `branch <ref>`, `detached`, `bare`,
/// `locked [reason]` and `prunable [reason]` lines. Unknown lines are ignored.
pub fn parse_porcelain(text: &str) -> Vec<Listed> {
    let mut out = Vec::new();
    let mut cur: Option<Listed> = None;
    for line in text.lines() {
        if line.is_empty() {
            out.extend(cur.take());
            continue;
        }
        let (key, val) = line.split_once(' ').unwrap_or((line, ""));
        if key == "worktree" {
            out.extend(cur.take());
            cur = Some(Listed {
                path: PathBuf::from(val),
                ..Listed::default()
            });
            continue;
        }
        let Some(c) = cur.as_mut() else { continue };
        match key {
            "HEAD" => c.head = Some(val.to_string()),
            "branch" => c.branch = Some(val.strip_prefix("refs/heads/").unwrap_or(val).to_string()),
            "bare" => c.bare = true,
            "prunable" => c.prunable = true,
            _ => {}
        }
    }
    out.extend(cur);
    out
}

/// The path as git would print it: symlinks resolved when it exists.
fn canon(p: &str) -> PathBuf {
    crate::platform::plain_path(std::fs::canonicalize(p).unwrap_or_else(|_| PathBuf::from(p)))
}

struct Row {
    id: i64,
    path: String,
    removed: bool,
}

/// Reconciles every clone with recorded worktrees; `now` stamps removals.
pub fn reconcile_worktrees(conn: &Connection, now: &str) -> Result<ReconcileReport, GitError> {
    let mut by_clone: HashMap<(String, String), Vec<Row>> = HashMap::new();
    {
        let mut st = conn.prepare(
            "SELECT w.id, w.path, w.removed_at IS NOT NULL, r.local_path, r.full_name
               FROM worktree w JOIN repo r ON r.id = w.repo_id
              WHERE r.local_path IS NOT NULL AND r.local_path <> ''
              ORDER BY w.id",
        )?;
        let rows = st.query_map([], |r| {
            Ok((
                Row {
                    id: r.get(0)?,
                    path: r.get(1)?,
                    removed: r.get(2)?,
                },
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?;
        for row in rows {
            let (row, clone, name) = row?;
            by_clone.entry((clone, name)).or_default().push(row);
        }
    }
    let mut clones: Vec<_> = by_clone.into_iter().collect();
    clones.sort_by(|a, b| a.0.cmp(&b.0));

    let mut report = ReconcileReport::default();
    for ((clone, name), rows) in clones {
        let listed = match git(Path::new(&clone), &["worktree", "list", "--porcelain"]) {
            Ok(text) => parse_porcelain(&text),
            Err(e) => {
                report.failed.push((name, e));
                continue;
            }
        };
        let live: HashMap<PathBuf, &Listed> = listed
            .iter()
            .filter(|l| !l.prunable && !l.bare)
            .map(|l| (canon(&l.path.to_string_lossy()), l))
            .collect();
        for row in rows {
            match live.get(&canon(&row.path)) {
                Some(l) => {
                    conn.execute(
                        "UPDATE worktree SET head_sha = COALESCE(?2, head_sha),
                                branch = ?3, removed_at = NULL
                          WHERE id = ?1",
                        params![row.id, l.head, l.branch],
                    )?;
                    if row.removed {
                        report.revived += 1;
                    } else {
                        report.kept += 1;
                    }
                }
                None if !row.removed => {
                    conn.execute(
                        "UPDATE worktree SET removed_at = ?2 WHERE id = ?1",
                        params![row.id, now],
                    )?;
                    report.removed += 1;
                }
                None => {}
            }
        }
    }
    Ok(report)
}

/// A mapped clone: `(repo id, path)`.
pub type MappedClone = (i64, PathBuf);

/// Every repo with a clone, for [`linked_worktrees`].
pub fn mapped_clones(conn: &Connection) -> Result<Vec<MappedClone>, GitError> {
    let mut st = conn.prepare(
        "SELECT id, local_path FROM repo WHERE local_path IS NOT NULL AND local_path <> '' ORDER BY id",
    )?;
    let rows = st.query_map([], |r| {
        Ok((r.get(0)?, PathBuf::from(r.get::<_, String>(1)?)))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Every live working tree of a clone, its own first. Runs git only.
pub fn all_worktrees(clone: &Path) -> Result<Vec<Listed>, GitError> {
    let text = git(clone, &["worktree", "list", "--porcelain"])?;
    Ok(parse_porcelain(&text)
        .into_iter()
        .enumerate()
        .filter(|(i, l)| *i == 0 || !l.prunable)
        .map(|(_, l)| l)
        .collect())
}

/// The live linked worktrees of one clone, without its main working tree
/// (which git always lists first). Runs git; touches no database.
pub fn linked_worktrees(clone: &Path) -> Result<Vec<Listed>, GitError> {
    let text = git(clone, &["worktree", "list", "--porcelain"])?;
    Ok(parse_porcelain(&text)
        .into_iter()
        .skip(1)
        .filter(|l| !l.prunable && !l.bare)
        .map(|l| Listed {
            path: canon(&l.path.to_string_lossy()),
            ..l
        })
        .collect())
}

/// The stored PR a worktree of `repo` belongs to: the one its
/// `octoloco/pr-<n>` branch names, else an open PR with this branch name at
/// this very commit. A name alone proves nothing: a fork's PR can come from a
/// branch called like one of mine.
fn pr_of(conn: &Connection, repo: i64, l: &Listed) -> Result<Option<String>, GitError> {
    let Some(branch) = l.branch.as_deref() else {
        return Ok(None);
    };
    let number = branch
        .strip_prefix(APP_BRANCHES)
        .and_then(|n| n.parse::<i64>().ok());
    let found = match number {
        Some(n) => conn.query_row(
            "SELECT node_id FROM pull_request WHERE repo_id = ?1 AND number = ?2",
            params![repo, n],
            |r| r.get(0),
        ),
        None => conn.query_row(
            "SELECT node_id FROM pull_request
              WHERE repo_id = ?1 AND state = 'OPEN' AND head_ref = ?2
                AND lower(head_sha) = lower(?3) ORDER BY number DESC LIMIT 1",
            params![repo, branch, l.head],
            |r| r.get(0),
        ),
    };
    Ok(found.optional()?)
}

/// Records each listed worktree no row has yet (removed rows count as had:
/// [`reconcile_worktrees`] revives those). Returns how many were added.
pub fn adopt_worktrees(
    conn: &Connection,
    listed: &[(i64, Listed)],
    now: &str,
) -> Result<usize, GitError> {
    let mut added = 0;
    for (repo, l) in listed {
        let pr = pr_of(conn, *repo, l)?;
        added += conn.execute(
            "INSERT INTO worktree (repo_id, pr_id, path, branch, head_sha, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT(path) DO NOTHING",
            params![repo, pr, l.path.to_string_lossy(), l.branch, l.head, now],
        )?;
    }
    Ok(added)
}
