//! `sync_state` bookkeeping (S9): one row per sync scope, e.g. `sync` for a
//! whole run and `discovery:<login>` for one org. The db layer owns the SQL;
//! callers record a finished run and read rows back.
//!
//! `last_error` only ever holds a short error code (e.g. `RateLimited`),
//! never free text: [`record_sync_run`] checks the code against an
//! allow-list (see [`is_error_code`]) and refuses anything else.

use rusqlite::types::ValueRef;
use rusqlite::{Connection, OptionalExtension, Row, params};

use super::detail::{MAX_ID_LEN, is_node_id};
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

/// Longest `sync_state` scope, cursor or etag accepted, in bytes.
pub const MAX_SYNC_FIELD_LEN: usize = MAX_ID_LEN;

/// Allow-list for a `sync_state` scope (and a cursor): the node-id alphabet
/// of the detail writes (ASCII letters, digits and `_ - = + / : .`),
/// 1..=[`MAX_SYNC_FIELD_LEN`] bytes, starting with a letter.
pub fn is_scope(s: &str) -> bool {
    is_node_id(s) && s.len() <= MAX_SYNC_FIELD_LEN && s.as_bytes()[0].is_ascii_alphabetic()
}

/// Allow-list for a scope prefix to clear: a valid scope that ends with
/// `:`, so a prefix names a whole namespace (`sweep:` never matches
/// `sweeper:x` or the bare `sweep` scope).
pub fn is_scope_prefix(s: &str) -> bool {
    is_scope(s) && s.ends_with(':')
}

/// Allow-list for a cursor: the node-id alphabet (covers GraphQL cursors
/// and timestamps), 1..=[`MAX_SYNC_FIELD_LEN`] bytes.
pub fn is_cursor(s: &str) -> bool {
    is_node_id(s) && s.len() <= MAX_SYNC_FIELD_LEN
}

/// Allow-list for an HTTP entity tag (RFC 9110): an optional `W/`, then a
/// double-quoted run of visible ASCII other than `"` and `\`,
/// at most [`MAX_SYNC_FIELD_LEN`] bytes in all.
pub fn is_etag(s: &str) -> bool {
    let opaque = s.strip_prefix("W/").unwrap_or(s);
    s.len() <= MAX_SYNC_FIELD_LEN
        && opaque.len() >= 2
        && opaque.starts_with('"')
        && opaque.ends_with('"')
        && opaque[1..opaque.len() - 1]
            .bytes()
            .all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\\')
}

/// A version marker: where a scope's remote data was last read up to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VersionMarker<'a> {
    pub scope: &'a str,
    pub etag: Option<&'a str>,
    pub cursor: Option<&'a str>,
}

fn refuse(field: &'static str, why: &'static str) -> DbError {
    DbError::InvalidSyncState { field, why }
}

fn check_marker(m: &VersionMarker) -> DbResult<()> {
    if !is_scope(m.scope) {
        return Err(refuse("scope", "not an allow-listed scope"));
    }
    if m.etag.is_some_and(|e| !is_etag(e)) {
        return Err(refuse("etag", "not an allow-listed entity tag"));
    }
    if m.cursor.is_some_and(|c| !is_cursor(c)) {
        return Err(refuse("cursor", "not an allow-listed cursor"));
    }
    Ok(())
}

/// Sets `scope`'s `etag` and `cursor` to exactly the marker's values
/// (`None` clears one), creating the row if needed. The run columns
/// (`last_started`, `last_success`, `last_error`) are never touched. Every
/// field is checked before anything is written, so a refused marker
/// ([`DbError::InvalidSyncState`]) writes nothing. One statement on `conn`:
/// pass a `&Transaction` to make it part of the caller's transaction.
pub fn write_version_marker(conn: &Connection, m: &VersionMarker) -> DbResult<()> {
    check_marker(m)?;
    conn.execute(
        "INSERT INTO sync_state (scope, etag, cursor) VALUES (?1, ?2, ?3)
         ON CONFLICT(scope) DO UPDATE SET etag = excluded.etag, cursor = excluded.cursor",
        params![m.scope, m.etag, m.cursor],
    )?;
    Ok(())
}

/// Deletes every row whose scope starts with `prefix` (compared byte for
/// byte: case-sensitive, no wildcards) and returns how many went. Refuses a
/// prefix that is not allow-listed ([`is_scope_prefix`]) without deleting.
/// One statement on `conn`: pass a `&Transaction` to join the caller's.
pub fn clear_sync_state_prefix(conn: &Connection, prefix: &str) -> DbResult<usize> {
    if !is_scope_prefix(prefix) {
        return Err(refuse("prefix", "not an allow-listed scope prefix"));
    }
    Ok(conn.execute(
        "DELETE FROM sync_state WHERE substr(scope, 1, length(?1)) = ?1",
        [prefix],
    )?)
}

const COLUMNS: &str = "scope, last_started, last_success, last_error, cursor, etag";

/// Column `idx` as text when it holds valid UTF-8 text, else `None`. A
/// blob, non-UTF-8 text, a number or NULL reads as an absent value instead
/// of failing the whole row, so one corrupted `cursor` or `etag` never
/// hides the row's scope and run timestamps. Valid text keeps its exact
/// bytes.
fn lenient_text(r: &Row, idx: usize) -> rusqlite::Result<Option<String>> {
    Ok(match r.get_ref(idx)? {
        ValueRef::Text(bytes) => std::str::from_utf8(bytes).ok().map(str::to_owned),
        ValueRef::Null | ValueRef::Integer(_) | ValueRef::Real(_) | ValueRef::Blob(_) => None,
    })
}

fn row(r: &Row) -> rusqlite::Result<SyncStateRow> {
    Ok(SyncStateRow {
        scope: r.get(0)?,
        last_started: r.get(1)?,
        last_success: r.get(2)?,
        last_error: r.get(3)?,
        cursor: lenient_text(r, 4)?,
        etag: lenient_text(r, 5)?,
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

    /// [`write_version_marker`] on the writer connection.
    pub fn write_version_marker(&self, m: &VersionMarker) -> DbResult<()> {
        self.write(|c| write_version_marker(c, m))
    }

    /// [`clear_sync_state_prefix`] on the writer connection.
    pub fn clear_sync_state_prefix(&self, prefix: &str) -> DbResult<usize> {
        self.write(|c| clear_sync_state_prefix(c, prefix))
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

#[cfg(test)]
#[path = "sync_state_marker_tests.rs"]
mod sync_state_marker_tests;

#[cfg(test)]
#[path = "sync_state_lenient_tests.rs"]
mod sync_state_lenient_tests;
