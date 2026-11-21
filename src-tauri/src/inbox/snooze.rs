//! Snooze wake-up (I12): returns snoozed PRs whose timer has ended to the
//! inbox.
//!
//! [`wake_expired_snoozes`] is a pure function over `pr_local_state`, so
//! the scheduler can call it on every tick without waiting for a sync. It
//! reads and writes no remote table and needs no sync to have run.

use rusqlite::Connection;

use super::derive::parse_ts;
use crate::db::{DbError, DbResult};

/// A timestamp as (whole seconds, nanoseconds), so sub-second parts
/// order correctly; `None` when it is not a valid timestamp.
fn instant(s: &str) -> Option<(i64, u32)> {
    let secs = parse_ts(s)?;
    let frac = s.get(19..s.len() - 1)?.strip_prefix('.').unwrap_or("");
    let digits: String = frac.chars().chain("000000000".chars()).take(9).collect();
    Some((secs, digits.parse().ok()?))
}

/// Moves every `SNOOZED` PR whose `snoozed_until` is at or before `now`
/// back to `INBOX` and clears its `snoozed_until`. Other columns (pin,
/// `done_at`, `handled_until`) are kept. Returns the woken PR ids, sorted.
///
/// Times are compared chronologically, not as strings. A row whose
/// `snoozed_until` is missing or unparsable is left alone. `now` must be a
/// `YYYY-MM-DDTHH:MM:SS[.fff]Z` timestamp.
pub fn wake_expired_snoozes(conn: &mut Connection, now: &str) -> DbResult<Vec<String>> {
    let now_key = instant(now).ok_or(DbError::InvalidLocalState {
        field: "now",
        why: "not a timestamp",
    })?;
    let tx = conn.transaction()?;
    let snoozed = {
        let mut stmt = tx.prepare(
            "SELECT pr_id, snoozed_until FROM pr_local_state WHERE disposition = 'SNOOZED'",
        )?;
        stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?
    };
    let mut woken: Vec<String> = snoozed
        .into_iter()
        .filter(|(_, until)| {
            until
                .as_deref()
                .and_then(instant)
                .is_some_and(|t| t <= now_key)
        })
        .map(|(id, _)| id)
        .collect();
    woken.sort();
    {
        let mut upd = tx.prepare(
            "UPDATE pr_local_state SET disposition = 'INBOX', snoozed_until = NULL
             WHERE pr_id = ?1 AND disposition = 'SNOOZED'",
        )?;
        for id in &woken {
            upd.execute([id])?;
        }
    }
    tx.commit()?;
    Ok(woken)
}
