//! Workspace create, rename, delete and list (U31). Deleting a workspace
//! removes its `workspace_repo` rows (the table cascades, and this module
//! also deletes them explicitly so it never depends on the pragma).

use rusqlite::{Connection, params};

use super::{Db, DbError, DbResult};

/// Longest workspace name accepted.
const MAX_NAME_CHARS: usize = 100;

/// One workspace as the UI lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceRow {
    pub id: i64,
    pub name: String,
    pub sort_order: i64,
}

/// Trims `name` and refuses an empty or over-long one. Names the rule only,
/// never the refused value.
fn clean_name(name: &str) -> DbResult<&str> {
    let name = name.trim();
    if name.is_empty() {
        return Err(DbError::InvalidWorkspace {
            field: "name",
            why: "must not be empty",
        });
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(DbError::InvalidWorkspace {
            field: "name",
            why: "is too long",
        });
    }
    Ok(name)
}

fn is_unique_violation(e: &rusqlite::Error) -> bool {
    matches!(e, rusqlite::Error::SqliteFailure(f, _)
        if f.code == rusqlite::ErrorCode::ConstraintViolation)
}

/// Creates a workspace and returns its id. It sorts after existing ones.
pub fn create_workspace(conn: &mut Connection, name: &str) -> DbResult<i64> {
    let name = clean_name(name)?;
    let tx = conn.transaction()?;
    let res = tx.execute(
        "INSERT INTO workspace (name, sort_order)
         VALUES (?1, (SELECT COALESCE(MAX(sort_order), 0) + 1 FROM workspace))",
        [name],
    );
    match res {
        Ok(_) => {}
        Err(e) if is_unique_violation(&e) => {
            return Err(DbError::InvalidWorkspace {
                field: "name",
                why: "is already used by another workspace",
            });
        }
        Err(e) => return Err(e.into()),
    }
    let id = tx.last_insert_rowid();
    tx.commit()?;
    Ok(id)
}

/// Renames workspace `id`. Refuses an unknown id or a taken name.
pub fn rename_workspace(conn: &mut Connection, id: i64, name: &str) -> DbResult<()> {
    let name = clean_name(name)?;
    let tx = conn.transaction()?;
    let n = match tx.execute(
        "UPDATE workspace SET name = ?1 WHERE id = ?2",
        params![name, id],
    ) {
        Ok(n) => n,
        Err(e) if is_unique_violation(&e) => {
            return Err(DbError::InvalidWorkspace {
                field: "name",
                why: "is already used by another workspace",
            });
        }
        Err(e) => return Err(e.into()),
    };
    match n {
        1 => Ok(tx.commit()?),
        _ => Err(DbError::UnknownWorkspace(id)),
    }
}

/// Deletes workspace `id` and its `workspace_repo` rows. Repos stay.
/// Refuses an unknown id.
pub fn delete_workspace(conn: &mut Connection, id: i64) -> DbResult<()> {
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM workspace_repo WHERE workspace_id = ?1", [id])?;
    let n = tx.execute("DELETE FROM workspace WHERE id = ?1", [id])?;
    match n {
        1 => Ok(tx.commit()?),
        _ => Err(DbError::UnknownWorkspace(id)),
    }
}

/// All workspaces in display order.
pub fn list_workspaces(conn: &Connection) -> DbResult<Vec<WorkspaceRow>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, sort_order FROM workspace
         ORDER BY sort_order, name COLLATE NOCASE, id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(WorkspaceRow {
            id: r.get(0)?,
            name: r.get(1)?,
            sort_order: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

impl Db {
    /// [`create_workspace`] on the writer connection.
    pub fn create_workspace(&self, name: &str) -> DbResult<i64> {
        self.write(|c| create_workspace(c, name))
    }

    /// [`rename_workspace`] on the writer connection.
    pub fn rename_workspace(&self, id: i64, name: &str) -> DbResult<()> {
        self.write(|c| rename_workspace(c, id, name))
    }

    /// [`delete_workspace`] on the writer connection.
    pub fn delete_workspace(&self, id: i64) -> DbResult<()> {
        self.write(|c| delete_workspace(c, id))
    }

    /// [`list_workspaces`] on a read connection.
    pub fn list_workspaces(&self) -> DbResult<Vec<WorkspaceRow>> {
        self.read(list_workspaces)
    }
}
