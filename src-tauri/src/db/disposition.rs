//! Local triage actions on `pr_local_state`: done, snooze, pin and unpin.
//! Each returns a [`LocalSnapshot`] of the row's prior state; undo passes
//! that snapshot back to [`restore_local_state`]. Local state only: no
//! remote table and no `last_viewed_*` or `note` column is touched.

use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::detail::{is_node_id, is_timestamp};
use super::{Db, DbError, DbResult};

/// `pr_local_state.disposition`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disposition {
    Inbox,
    Done,
    Snoozed,
}

impl Disposition {
    fn as_str(self) -> &'static str {
        match self {
            Self::Inbox => "INBOX",
            Self::Done => "DONE",
            Self::Snoozed => "SNOOZED",
        }
    }

    fn parse(s: &str) -> DbResult<Self> {
        match s {
            "INBOX" => Ok(Self::Inbox),
            "DONE" => Ok(Self::Done),
            "SNOOZED" => Ok(Self::Snoozed),
            _ => Err(refuse("disposition", "not a known disposition")),
        }
    }
}

/// The undoable columns of one `pr_local_state` row. A PR without a row
/// snapshots as the schema defaults (inbox, unpinned, no times).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalSnapshot {
    pub disposition: Disposition,
    pub pinned: bool,
    pub done_at: Option<String>,
    pub snoozed_until: Option<String>,
    pub handled_until: Option<String>,
}

impl Default for LocalSnapshot {
    fn default() -> Self {
        Self {
            disposition: Disposition::Inbox,
            pinned: false,
            done_at: None,
            snoozed_until: None,
            handled_until: None,
        }
    }
}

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

fn check_time(field: &'static str, t: Option<&str>) -> DbResult<()> {
    match t {
        Some(t) if !is_timestamp(t) => Err(refuse(field, "not a timestamp")),
        _ => Ok(()),
    }
}

fn snapshot(tx: &Transaction, pr_id: &str) -> DbResult<LocalSnapshot> {
    let row = tx
        .query_row(
            "SELECT disposition, pinned, done_at, snoozed_until, handled_until
             FROM pr_local_state WHERE pr_id = ?1",
            [pr_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                ))
            },
        )
        .optional()?;
    match row {
        None => Ok(LocalSnapshot::default()),
        Some((d, pinned, done_at, snoozed_until, handled_until)) => Ok(LocalSnapshot {
            disposition: Disposition::parse(&d)?,
            pinned: pinned != 0,
            done_at,
            snoozed_until,
            handled_until,
        }),
    }
}

/// Writes `s` to the row for `pr_id`, creating it when missing.
fn write(tx: &Transaction, pr_id: &str, s: &LocalSnapshot) -> DbResult<()> {
    tx.execute(
        "INSERT INTO pr_local_state
           (pr_id, disposition, pinned, done_at, snoozed_until, handled_until)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(pr_id) DO UPDATE SET
           disposition = excluded.disposition,
           pinned = excluded.pinned,
           done_at = excluded.done_at,
           snoozed_until = excluded.snoozed_until,
           handled_until = excluded.handled_until",
        params![
            pr_id,
            s.disposition.as_str(),
            i64::from(s.pinned),
            s.done_at,
            s.snoozed_until,
            s.handled_until,
        ],
    )?;
    Ok(())
}

/// Reads the prior state, applies `change`, writes it, and returns the
/// prior state, all in one transaction.
fn apply(
    conn: &mut Connection,
    pr_id: &str,
    change: impl FnOnce(&mut LocalSnapshot),
) -> DbResult<LocalSnapshot> {
    let tx = conn.transaction()?;
    let prior = snapshot(&tx, pr_id)?;
    let mut next = prior.clone();
    change(&mut next);
    write(&tx, pr_id, &next)?;
    tx.commit()?;
    Ok(prior)
}

/// Marks `pr_id` done at `now`, with `handled_until` the latest event time
/// seen (`None` when the PR has no events). Clears `snoozed_until`.
pub fn mark_done(
    conn: &mut Connection,
    pr_id: &str,
    now: &str,
    handled_until: Option<&str>,
) -> DbResult<LocalSnapshot> {
    check_pr(pr_id)?;
    check_time("done_at", Some(now))?;
    check_time("handled_until", handled_until)?;
    apply(conn, pr_id, |s| {
        s.disposition = Disposition::Done;
        s.done_at = Some(now.to_string());
        s.snoozed_until = None;
        s.handled_until = handled_until.map(str::to_string);
    })
}

/// Snoozes `pr_id` until `until`, with `handled_until` the latest event time
/// seen, so only later activity ends the snooze early. An existing later
/// `handled_until` is kept.
pub fn snooze(
    conn: &mut Connection,
    pr_id: &str,
    until: &str,
    handled_until: Option<&str>,
) -> DbResult<LocalSnapshot> {
    check_pr(pr_id)?;
    check_time("snoozed_until", Some(until))?;
    check_time("handled_until", handled_until)?;
    apply(conn, pr_id, |s| {
        s.disposition = Disposition::Snoozed;
        s.snoozed_until = Some(until.to_string());
        if s.handled_until.as_deref() < handled_until {
            s.handled_until = handled_until.map(str::to_string);
        }
    })
}

/// Brings a snoozed `pr_id` back now.
pub fn unsnooze(conn: &mut Connection, pr_id: &str) -> DbResult<LocalSnapshot> {
    check_pr(pr_id)?;
    apply(conn, pr_id, |s| {
        s.disposition = Disposition::Inbox;
        s.snoozed_until = None;
    })
}

/// Pins (`true`) or unpins (`false`) `pr_id`.
pub fn set_pinned(conn: &mut Connection, pr_id: &str, pinned: bool) -> DbResult<LocalSnapshot> {
    check_pr(pr_id)?;
    apply(conn, pr_id, |s| s.pinned = pinned)
}

/// Undo: writes `snapshot` back to `pr_id` exactly. Returns the state it
/// replaced, so a redo can restore that in turn.
pub fn restore_local_state(
    conn: &mut Connection,
    pr_id: &str,
    snapshot: &LocalSnapshot,
) -> DbResult<LocalSnapshot> {
    check_pr(pr_id)?;
    check_time("done_at", snapshot.done_at.as_deref())?;
    check_time("snoozed_until", snapshot.snoozed_until.as_deref())?;
    check_time("handled_until", snapshot.handled_until.as_deref())?;
    apply(conn, pr_id, |s| *s = snapshot.clone())
}

impl Db {
    /// [`mark_done`] on the writer connection.
    pub fn mark_done(
        &self,
        pr_id: &str,
        now: &str,
        handled_until: Option<&str>,
    ) -> DbResult<LocalSnapshot> {
        self.write(|c| mark_done(c, pr_id, now, handled_until))
    }

    /// [`snooze`] on the writer connection.
    pub fn snooze(
        &self,
        pr_id: &str,
        until: &str,
        handled_until: Option<&str>,
    ) -> DbResult<LocalSnapshot> {
        self.write(|c| snooze(c, pr_id, until, handled_until))
    }

    /// [`set_pinned`] on the writer connection.
    pub fn set_pinned(&self, pr_id: &str, pinned: bool) -> DbResult<LocalSnapshot> {
        self.write(|c| set_pinned(c, pr_id, pinned))
    }

    /// [`restore_local_state`] on the writer connection.
    pub fn restore_local_state(
        &self,
        pr_id: &str,
        snapshot: &LocalSnapshot,
    ) -> DbResult<LocalSnapshot> {
        self.write(|c| restore_local_state(c, pr_id, snapshot))
    }
}

#[cfg(test)]
#[path = "disposition_tests.rs"]
mod disposition_tests;
