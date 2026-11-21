//! U9: per-file rows of a PR's changed-files list. `store_pr_files` replaces
//! a PR's rows in one transaction; `load_pr_files` reads them back ordered by
//! path. Touches only `pr_file`: no `pr_local_state` or `pull_request` write.

use rusqlite::{Connection, OptionalExtension, params};

use super::detail::is_node_id;
use super::{Db, DbError, DbResult};

/// Longest accepted file path, in bytes.
pub const MAX_PATH_LEN: usize = 4096;

const STATUSES: [&str; 6] = [
    "added", "modified", "removed", "renamed", "copied", "changed",
];

/// One changed file of a PR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrFileRow {
    pub path: String,
    pub additions: u32,
    pub deletions: u32,
    pub status: String,
}

fn refuse(field: &'static str, why: &'static str) -> DbError {
    DbError::InvalidPrFile { field, why }
}

fn check_pr(pr_id: &str) -> DbResult<()> {
    if is_node_id(pr_id) {
        Ok(())
    } else {
        Err(refuse("pr_id", "not a node id"))
    }
}

fn check_row(f: &PrFileRow) -> DbResult<()> {
    if f.path.is_empty() {
        return Err(refuse("path", "empty"));
    }
    if f.path.len() > MAX_PATH_LEN {
        return Err(refuse("path", "too long"));
    }
    if f.path.contains('\0') {
        return Err(refuse("path", "contains a NUL"));
    }
    if !STATUSES.contains(&f.status.as_str()) {
        return Err(refuse("status", "not a known change status"));
    }
    Ok(())
}

/// Replaces the stored files of `pr_id` with `files`. Every input is checked
/// before anything is written, and the delete and inserts share one
/// transaction, so a refusal leaves the previous rows intact. A PR that is
/// not stored is refused with [`DbError::UnknownPr`]. A path listed twice is
/// refused as `path`.
pub fn store_pr_files(conn: &mut Connection, pr_id: &str, files: &[PrFileRow]) -> DbResult<()> {
    check_pr(pr_id)?;
    check_files(files)?;
    let tx = conn.transaction()?;
    store_pr_files_in(&tx, pr_id, files)?;
    tx.commit()?;
    Ok(())
}

fn check_files(files: &[PrFileRow]) -> DbResult<()> {
    let mut seen = std::collections::HashSet::new();
    for f in files {
        check_row(f)?;
        if !seen.insert(f.path.as_str()) {
            return Err(refuse("path", "listed twice"));
        }
    }
    Ok(())
}

/// [`store_pr_files`] without its own transaction, for a caller that already
/// holds one: the same checks (all before any write), the same unknown-PR
/// refusal and the same delete-then-insert. The writes commit or roll back
/// with the caller's transaction.
pub fn store_pr_files_in(conn: &Connection, pr_id: &str, files: &[PrFileRow]) -> DbResult<()> {
    check_pr(pr_id)?;
    check_files(files)?;
    let known = conn
        .query_row(
            "SELECT 1 FROM pull_request WHERE node_id = ?1",
            [pr_id],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if !known {
        return Err(DbError::UnknownPr(pr_id.to_string()));
    }
    conn.execute("DELETE FROM pr_file WHERE pr_id = ?1", [pr_id])?;
    let mut ins = conn.prepare(
        "INSERT INTO pr_file (pr_id, path, additions, deletions, status)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for f in files {
        ins.execute(params![pr_id, f.path, f.additions, f.deletions, f.status])?;
    }
    Ok(())
}

/// Sets `pull_request.changed_files` for `pr_id` to `total` and nothing else.
/// A PR that is not stored is left alone (no row changes, no error). A total
/// above `i64::MAX` is refused as `total`.
pub fn set_pr_files_total(conn: &Connection, pr_id: &str, total: u64) -> DbResult<()> {
    check_pr(pr_id)?;
    let total = i64::try_from(total).map_err(|_| refuse("total", "too large"))?;
    conn.execute(
        "UPDATE pull_request SET changed_files = ?2 WHERE node_id = ?1",
        params![pr_id, total],
    )?;
    Ok(())
}

/// The stored files of `pr_id`, ordered by path (empty when none).
pub fn load_pr_files(conn: &Connection, pr_id: &str) -> DbResult<Vec<PrFileRow>> {
    check_pr(pr_id)?;
    let mut st = conn.prepare(
        "SELECT path, additions, deletions, status FROM pr_file
         WHERE pr_id = ?1 ORDER BY path",
    )?;
    let rows = st.query_map([pr_id], |r| {
        Ok(PrFileRow {
            path: r.get(0)?,
            additions: r.get(1)?,
            deletions: r.get(2)?,
            status: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

impl Db {
    /// [`store_pr_files`] on the writer connection.
    pub fn store_pr_files(&self, pr_id: &str, files: &[PrFileRow]) -> DbResult<()> {
        self.write(|c| store_pr_files(c, pr_id, files))
    }

    /// [`load_pr_files`] on a read connection.
    pub fn pr_files(&self, pr_id: &str) -> DbResult<Vec<PrFileRow>> {
        self.read(|c| load_pr_files(c, pr_id))
    }
}

#[cfg(test)]
#[path = "pr_files_tests.rs"]
mod pr_files_tests;
