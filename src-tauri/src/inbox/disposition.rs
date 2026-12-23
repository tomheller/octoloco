//! Inbox dispositions (I10): mark done, snooze, pin, unpin and undo.
//!
//! Each action writes `pr_local_state` through the data-lane functions in
//! [`crate::db::disposition`] and returns an [`Undo`] holding the PR's
//! prior state. [`undo`] writes that state back and returns the [`Undo`]
//! for the state it replaced, so undoing an undo redoes the action.
//!
//! `mark_done` and `snooze` set `handled_until` to the latest `pr_event.occurred_at` of
//! that PR (`None` when the PR has no events), so only events after it
//! resurface the PR.

use rusqlite::Connection;

use super::derive::parse_ts;
use crate::db::DbResult;
use crate::db::disposition::{self as db, LocalSnapshot};

/// What [`undo`] needs to put a PR back as it was before an action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Undo {
    pub pr_id: String,
    pub prior: LocalSnapshot,
}

fn undo_for(pr_id: &str, prior: LocalSnapshot) -> Undo {
    Undo {
        pr_id: pr_id.to_string(),
        prior,
    }
}

/// The latest event time recorded for `pr_id`, chronologically (unparsable
/// times are skipped); `None` when it has none.
pub fn latest_event_time(conn: &Connection, pr_id: &str) -> DbResult<Option<String>> {
    let mut stmt = conn.prepare("SELECT occurred_at FROM pr_event WHERE pr_id = ?1")?;
    let times = stmt
        .query_map([pr_id], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(times
        .into_iter()
        .filter_map(|t| parse_ts(&t).map(|secs| (secs, t)))
        .max()
        .map(|(_, t)| t))
}

/// Marks `pr_id` done at `now`; `handled_until` becomes its latest event
/// time.
pub fn mark_done(conn: &mut Connection, pr_id: &str, now: &str) -> DbResult<Undo> {
    let handled = latest_event_time(conn, pr_id)?;
    let prior = db::mark_done(conn, pr_id, now, handled.as_deref())?;
    Ok(undo_for(pr_id, prior))
}

/// Snoozes `pr_id` until `until`; what has happened so far is handled, so
/// only newer activity brings it back early.
pub fn snooze(conn: &mut Connection, pr_id: &str, until: &str) -> DbResult<Undo> {
    let handled = latest_event_time(conn, pr_id)?;
    let prior = db::snooze(conn, pr_id, until, handled.as_deref())?;
    Ok(undo_for(pr_id, prior))
}

/// Brings a snoozed `pr_id` back now.
pub fn unsnooze(conn: &mut Connection, pr_id: &str) -> DbResult<Undo> {
    let prior = db::unsnooze(conn, pr_id)?;
    Ok(undo_for(pr_id, prior))
}

/// Pins `pr_id`.
pub fn pin(conn: &mut Connection, pr_id: &str) -> DbResult<Undo> {
    let prior = db::set_pinned(conn, pr_id, true)?;
    Ok(undo_for(pr_id, prior))
}

/// Unpins `pr_id`.
pub fn unpin(conn: &mut Connection, pr_id: &str) -> DbResult<Undo> {
    let prior = db::set_pinned(conn, pr_id, false)?;
    Ok(undo_for(pr_id, prior))
}

/// Restores the state from before the action that returned `u`. Returns
/// the [`Undo`] that reverts this undo.
pub fn undo(conn: &mut Connection, u: &Undo) -> DbResult<Undo> {
    let replaced = db::restore_local_state(conn, &u.pr_id, &u.prior)?;
    Ok(undo_for(&u.pr_id, replaced))
}
