//! Repo mute inside a workspace (U32): `set_repo_muted` writes
//! `repo.is_muted`, and `workspace_repos` reads a workspace's repos with
//! the stored mute. A muted repo is excluded from `v_inbox` by the view
//! (migration 0011), so this module only stores and reports the flag.

use rusqlite::{Connection, params};

use super::{Db, DbError, DbResult};

/// One repo of a workspace as the UI shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceRepoRow {
    pub repo_id: i64,
    pub full_name: String,
    pub is_muted: bool,
}

/// Sets `is_muted` on exactly one repo. Refuses an unknown repo id
/// without changing anything.
pub fn set_repo_muted(conn: &mut Connection, repo_id: i64, muted: bool) -> DbResult<()> {
    let tx = conn.transaction()?;
    let n = tx.execute(
        "UPDATE repo SET is_muted = ?1 WHERE id = ?2",
        params![i64::from(muted), repo_id],
    )?;
    match n {
        1 => Ok(tx.commit()?),
        _ => Err(DbError::UnknownRepoId(repo_id)),
    }
}

/// The repos of workspace `workspace_id`, ordered by full name, each with
/// its stored mute. An unknown workspace yields an empty list.
pub fn workspace_repos(conn: &Connection, workspace_id: i64) -> DbResult<Vec<WorkspaceRepoRow>> {
    let mut stmt = conn.prepare(
        "SELECT r.id, r.full_name, r.is_muted
         FROM workspace_repo wr
         JOIN repo r ON r.id = wr.repo_id
         WHERE wr.workspace_id = ?1
         ORDER BY r.full_name COLLATE NOCASE, r.id",
    )?;
    let rows = stmt.query_map([workspace_id], |r| {
        Ok(WorkspaceRepoRow {
            repo_id: r.get(0)?,
            full_name: r.get(1)?,
            is_muted: r.get::<_, i64>(2)? != 0,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

impl Db {
    /// [`set_repo_muted`] on the writer connection.
    pub fn set_repo_muted(&self, repo_id: i64, muted: bool) -> DbResult<()> {
        self.write(|c| set_repo_muted(c, repo_id, muted))
    }

    /// [`workspace_repos`] on a read connection.
    pub fn workspace_repos(&self, workspace_id: i64) -> DbResult<Vec<WorkspaceRepoRow>> {
        self.read(|c| workspace_repos(c, workspace_id))
    }
}
