//! Repo ignore: `set_repo_ignored` writes `repo.is_ignored`, and
//! `list_ignored_repos` reads the ignored repos. An ignored repo is
//! excluded from `v_inbox` by the view; this module only stores and
//! reports the flag and never touches `pr_local_state`.

use rusqlite::{Connection, params};

use super::{Db, DbError, DbResult};

/// One ignored repo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IgnoredRepoRow {
    pub repo_id: i64,
    pub full_name: String,
}

/// Sets `is_ignored` on exactly one repo. Refuses an unknown repo id
/// without changing anything.
pub fn set_repo_ignored(conn: &mut Connection, repo_id: i64, ignored: bool) -> DbResult<()> {
    let tx = conn.transaction()?;
    let n = tx.execute(
        "UPDATE repo SET is_ignored = ?1 WHERE id = ?2",
        params![i64::from(ignored), repo_id],
    )?;
    match n {
        1 => Ok(tx.commit()?),
        _ => Err(DbError::UnknownRepoId(repo_id)),
    }
}

/// The ignored repos, ordered by full name.
pub fn list_ignored_repos(conn: &Connection) -> DbResult<Vec<IgnoredRepoRow>> {
    let mut stmt = conn.prepare(
        "SELECT id, full_name FROM repo WHERE is_ignored = 1
         ORDER BY full_name COLLATE NOCASE, id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(IgnoredRepoRow {
            repo_id: r.get(0)?,
            full_name: r.get(1)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

impl Db {
    /// [`set_repo_ignored`] on the writer connection.
    pub fn set_repo_ignored(&self, repo_id: i64, ignored: bool) -> DbResult<()> {
        self.write(|c| set_repo_ignored(c, repo_id, ignored))
    }

    /// [`list_ignored_repos`] on a read connection.
    pub fn list_ignored_repos(&self) -> DbResult<Vec<IgnoredRepoRow>> {
        self.read(list_ignored_repos)
    }
}
