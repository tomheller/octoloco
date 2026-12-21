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
//! wipes the table. Worktrees git lists that no row records are left
//! alone: they may be the user's own.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, params};

use super::cmd::{GitError, git};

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
