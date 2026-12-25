//! PR viewed state (U11): `last_viewed_at` and `last_viewed_sha` on
//! `pr_local_state`, set when the pane is focused. Local state only: no
//! remote table is written, and every other `pr_local_state` column
//! (disposition, snoozed_until, note, ...) is left as it was.

use rusqlite::{Connection, params};

use super::detail::{is_node_id, is_timestamp};
use super::{Db, DbError, DbResult};

/// A git SHA: 40 or 64 hex digits, any case.
pub fn is_git_sha(s: &str) -> bool {
    (s.len() == 40 || s.len() == 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn refuse(field: &'static str, why: &'static str) -> DbError {
    DbError::InvalidViewed { field, why }
}

/// Records that PR `pr_id` was viewed at `viewed_at` with head `sha`,
/// creating its `pr_local_state` row when missing. Every input is checked
/// before anything is written; a refusal ([`DbError::InvalidViewed`]) names
/// the field only, never the refused value. The sha is stored lower case.
pub fn mark_pr_viewed(conn: &Connection, pr_id: &str, viewed_at: &str, sha: &str) -> DbResult<()> {
    if !is_node_id(pr_id) {
        return Err(refuse("pr_id", "not a node id"));
    }
    if !is_timestamp(viewed_at) {
        return Err(refuse("last_viewed_at", "not a timestamp"));
    }
    if !is_git_sha(sha) {
        return Err(refuse("last_viewed_sha", "not a git sha"));
    }
    conn.execute(
        "INSERT INTO pr_local_state (pr_id, last_viewed_at, last_viewed_sha)
         VALUES (?1, ?2, ?3)
         ON CONFLICT(pr_id) DO UPDATE SET
           last_viewed_at = excluded.last_viewed_at,
           last_viewed_sha = excluded.last_viewed_sha",
        params![pr_id, viewed_at, sha.to_ascii_lowercase()],
    )?;
    super::talk::first_look(conn, pr_id, viewed_at)?;
    Ok(())
}

impl Db {
    /// [`mark_pr_viewed`] on the writer connection.
    pub fn mark_pr_viewed(&self, pr_id: &str, viewed_at: &str, sha: &str) -> DbResult<()> {
        self.write(|c| mark_pr_viewed(c, pr_id, viewed_at, sha))
    }
}

#[cfg(test)]
#[path = "viewed_tests.rs"]
mod viewed_tests;
