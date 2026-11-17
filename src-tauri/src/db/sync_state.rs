//! `sync_state` bookkeeping (S9): one row per sync scope, e.g. `sync` for a
//! whole run and `discovery:<login>` for one org. The db layer owns the SQL;
//! callers record a finished run and read rows back.
//!
//! `last_error` only ever holds a short error code (e.g. `RateLimited`),
//! never free text: [`record_sync_run`] checks the code against an
//! allow-list (see [`is_error_code`]) and refuses anything else.

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{Db, DbError, DbResult};

/// Longest error code accepted for `sync_state.last_error`.
pub const MAX_ERROR_CODE_LEN: usize = 32;

/// One `sync_state` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncStateRow {
    pub scope: String,
    pub last_started: Option<String>,
    pub last_success: Option<String>,
    pub last_error: Option<String>,
    pub cursor: Option<String>,
    pub etag: Option<String>,
}

/// Allow-list for an error code: an ASCII letter, then ASCII letters,
/// digits or '_', at most [`MAX_ERROR_CODE_LEN`] bytes. Spaces, punctuation,
/// control characters, non-ASCII and long messages are all refused.
pub fn is_error_code(code: &str) -> bool {
    code.len() <= MAX_ERROR_CODE_LEN
        && code.bytes().next().is_some_and(|b| b.is_ascii_alphabetic())
        && code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Upserts the row for `scope` after a run that started at `started` and
/// ended at `finished`. `last_started` is always set. On success
/// (`error` is `None`) `last_success` becomes `finished` and `last_error`
/// is cleared; on failure `last_error` is the code and the previous
/// `last_success` is kept. `cursor` and `etag` are never touched. Refuses
/// an error that is not a short code ([`is_error_code`]) without writing.
pub fn record_sync_run(
    conn: &Connection,
    scope: &str,
    started: &str,
    finished: &str,
    error: Option<&str>,
) -> DbResult<()> {
    if let Some(code) = error.filter(|c| !is_error_code(c)) {
        return Err(DbError::InvalidSyncErrorCode(
            code.chars().take(64).collect(),
        ));
    }
    let success = error.is_none().then_some(finished);
    conn.execute(
        "INSERT INTO sync_state (scope, last_started, last_success, last_error)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(scope) DO UPDATE SET
           last_started = excluded.last_started,
           last_success = COALESCE(excluded.last_success, sync_state.last_success),
           last_error   = excluded.last_error",
        params![scope, started, success, error],
    )?;
    Ok(())
}

const COLUMNS: &str = "scope, last_started, last_success, last_error, cursor, etag";

fn row(r: &Row) -> rusqlite::Result<SyncStateRow> {
    Ok(SyncStateRow {
        scope: r.get(0)?,
        last_started: r.get(1)?,
        last_success: r.get(2)?,
        last_error: r.get(3)?,
        cursor: r.get(4)?,
        etag: r.get(5)?,
    })
}

/// The row for `scope`, if it has one.
pub fn read_sync_state(conn: &Connection, scope: &str) -> DbResult<Option<SyncStateRow>> {
    Ok(conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM sync_state WHERE scope = ?1"),
            [scope],
            row,
        )
        .optional()?)
}

/// Every row, ordered by scope.
pub fn list_sync_states(conn: &Connection) -> DbResult<Vec<SyncStateRow>> {
    let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM sync_state ORDER BY scope"))?;
    let rows = stmt.query_map([], row)?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

impl Db {
    /// [`record_sync_run`] on the writer connection.
    pub fn record_sync_run(
        &self,
        scope: &str,
        started: &str,
        finished: &str,
        error: Option<&str>,
    ) -> DbResult<()> {
        self.write(|c| record_sync_run(c, scope, started, finished, error))
    }

    /// [`read_sync_state`] on a read connection.
    pub fn sync_state(&self, scope: &str) -> DbResult<Option<SyncStateRow>> {
        self.read(|c| read_sync_state(c, scope))
    }

    /// [`list_sync_states`] on a read connection.
    pub fn sync_states(&self) -> DbResult<Vec<SyncStateRow>> {
        self.read(list_sync_states)
    }
}

#[cfg(test)]
#[path = "sync_state_tests.rs"]
mod sync_state_tests;
