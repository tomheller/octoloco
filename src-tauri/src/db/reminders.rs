//! I14: one local follow-up reminder due time per PR. Local state only:
//! `pr_reminder` has no foreign key to `pull_request`, so remote upserts
//! leave it alone, and nothing here has any path to GitHub.

use rusqlite::{Connection, OptionalExtension, params};

use super::detail::{is_node_id, is_timestamp};
use super::{Db, DbError, DbResult};

fn refuse(field: &'static str, why: &'static str) -> DbError {
    DbError::InvalidLocalState { field, why }
}

fn check_pr(pr_id: &str) -> DbResult<()> {
    if is_node_id(pr_id) {
        Ok(())
    } else {
        Err(refuse("pr_id", "not a node id"))
    }
}

/// Stores `due_at` as the reminder for `pr_id`, replacing any earlier one.
/// Inputs are checked before anything is written.
pub fn set_pr_reminder(conn: &Connection, pr_id: &str, due_at: &str, at: &str) -> DbResult<()> {
    check_pr(pr_id)?;
    if !is_timestamp(due_at) {
        return Err(refuse("due_at", "not a timestamp"));
    }
    if !is_timestamp(at) {
        return Err(refuse("updated_at", "not a timestamp"));
    }
    conn.execute(
        "INSERT INTO pr_reminder (pr_id, due_at, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(pr_id) DO UPDATE SET
           due_at = excluded.due_at, updated_at = excluded.updated_at",
        params![pr_id, due_at, at],
    )?;
    Ok(())
}

/// Removes the reminder for `pr_id`; a no-op when there is none.
pub fn clear_pr_reminder(conn: &Connection, pr_id: &str) -> DbResult<()> {
    check_pr(pr_id)?;
    conn.execute("DELETE FROM pr_reminder WHERE pr_id = ?1", [pr_id])?;
    Ok(())
}

/// The reminder due time for `pr_id`, or `None` when there is none.
pub fn get_pr_reminder(conn: &Connection, pr_id: &str) -> DbResult<Option<String>> {
    check_pr(pr_id)?;
    Ok(conn
        .query_row(
            "SELECT due_at FROM pr_reminder WHERE pr_id = ?1",
            [pr_id],
            |r| r.get(0),
        )
        .optional()?)
}

impl Db {
    /// [`set_pr_reminder`] on the writer connection.
    pub fn set_pr_reminder(&self, pr_id: &str, due_at: &str, at: &str) -> DbResult<()> {
        self.write(|c| set_pr_reminder(c, pr_id, due_at, at))
    }

    /// [`clear_pr_reminder`] on the writer connection.
    pub fn clear_pr_reminder(&self, pr_id: &str) -> DbResult<()> {
        self.write(|c| clear_pr_reminder(c, pr_id))
    }
}

#[cfg(test)]
#[path = "reminders_tests.rs"]
mod reminders_tests;
