//! Disposition commands: `mark_done`, `snooze`, `pin`, `unpin` and `undo`.
//!
//! Each calls the inbox disposition function of the same name
//! (`crate::inbox::disposition`) on the writer connection and returns its
//! undo snapshot as an [`UndoToken`]; `undo` takes a token back in and
//! returns the token that reverts it. Local state only; never starts gh.
//! Failures cross IPC as typed codes only, never the refused value.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use crate::db::disposition::{Disposition, LocalSnapshot};
use crate::db::writers::now_iso;
use crate::db::{Db, DbError};
use crate::inbox::disposition::{self as inbox, Undo};

/// Why a disposition command failed. Codes only: never the refused value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum DispositionError {
    /// The PR id is not a GitHub node id.
    BadPrId,
    /// A time is not a `YYYY-MM-DDTHH:MM:SSZ` timestamp.
    BadTime,
    /// An undo token's disposition is not INBOX, DONE or SNOOZED.
    BadSnapshot,
    /// Reading or writing the local database failed.
    Database,
}

impl From<&DbError> for DispositionError {
    fn from(e: &DbError) -> Self {
        match e {
            DbError::InvalidLocalState { field: "pr_id", .. } => Self::BadPrId,
            DbError::InvalidLocalState {
                field: "done_at" | "snoozed_until" | "handled_until",
                ..
            } => Self::BadTime,
            DbError::InvalidLocalState {
                field: "disposition",
                ..
            } => Self::BadSnapshot,
            _ => Self::Database,
        }
    }
}

fn db_err(e: DbError) -> DispositionError {
    DispositionError::from(&e)
}

/// A PR's local state before an action; hand it to `undo` to put it back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct UndoToken {
    pub pr_id: String,
    /// INBOX, DONE or SNOOZED.
    pub disposition: String,
    pub pinned: bool,
    pub done_at: Option<String>,
    pub snoozed_until: Option<String>,
    pub handled_until: Option<String>,
}

fn disposition_name(d: Disposition) -> &'static str {
    match d {
        Disposition::Inbox => "INBOX",
        Disposition::Done => "DONE",
        Disposition::Snoozed => "SNOOZED",
    }
}

impl From<Undo> for UndoToken {
    fn from(u: Undo) -> Self {
        Self {
            pr_id: u.pr_id,
            disposition: disposition_name(u.prior.disposition).into(),
            pinned: u.prior.pinned,
            done_at: u.prior.done_at,
            snoozed_until: u.prior.snoozed_until,
            handled_until: u.prior.handled_until,
        }
    }
}

impl TryFrom<UndoToken> for Undo {
    type Error = DispositionError;
    fn try_from(t: UndoToken) -> Result<Self, DispositionError> {
        let disposition = match t.disposition.as_str() {
            "INBOX" => Disposition::Inbox,
            "DONE" => Disposition::Done,
            "SNOOZED" => Disposition::Snoozed,
            _ => return Err(DispositionError::BadSnapshot),
        };
        Ok(Undo {
            pr_id: t.pr_id,
            prior: LocalSnapshot {
                disposition,
                pinned: t.pinned,
                done_at: t.done_at,
                snoozed_until: t.snoozed_until,
                handled_until: t.handled_until,
            },
        })
    }
}

fn run(
    db: &Db,
    f: impl FnOnce(&mut rusqlite::Connection) -> crate::db::DbResult<Undo>,
) -> Result<UndoToken, DispositionError> {
    db.write(f).map(UndoToken::from).map_err(db_err)
}

/// Marks `pr_id` done at `now`.
pub fn mark_done_at(db: &Db, pr_id: &str, now: &str) -> Result<UndoToken, DispositionError> {
    run(db, |c| inbox::mark_done(c, pr_id, now))
}

/// Marks `pr_id` done now.
pub fn mark_done_with(db: &Db, pr_id: &str) -> Result<UndoToken, DispositionError> {
    mark_done_at(db, pr_id, &now_iso())
}

/// Snoozes `pr_id` until `until`.
pub fn snooze_with(db: &Db, pr_id: &str, until: &str) -> Result<UndoToken, DispositionError> {
    run(db, |c| inbox::snooze(c, pr_id, until))
}

/// Ends `pr_id`'s snooze.
pub fn unsnooze_with(db: &Db, pr_id: &str) -> Result<UndoToken, DispositionError> {
    run(db, |c| inbox::unsnooze(c, pr_id))
}

/// Pins `pr_id`.
pub fn pin_with(db: &Db, pr_id: &str) -> Result<UndoToken, DispositionError> {
    run(db, |c| inbox::pin(c, pr_id))
}

/// Unpins `pr_id`.
pub fn unpin_with(db: &Db, pr_id: &str) -> Result<UndoToken, DispositionError> {
    run(db, |c| inbox::unpin(c, pr_id))
}

/// Puts back the state in `token`; returns the token that reverts this.
pub fn undo_with(db: &Db, token: UndoToken) -> Result<UndoToken, DispositionError> {
    let u = Undo::try_from(token)?;
    run(db, |c| inbox::undo(c, &u))
}

/// Marks a PR done now (database only; never starts gh).
#[tauri::command]
#[specta::specta]
pub fn mark_done(db: State<'_, Arc<Db>>, pr_id: String) -> Result<UndoToken, DispositionError> {
    mark_done_with(&db, &pr_id)
}

/// Ends a PR's snooze (database only; never starts gh).
#[tauri::command]
#[specta::specta]
pub fn unsnooze(db: State<'_, Arc<Db>>, pr_id: String) -> Result<UndoToken, DispositionError> {
    unsnooze_with(&db, &pr_id)
}

/// Snoozes a PR until `until` (database only; never starts gh).
#[tauri::command]
#[specta::specta]
pub fn snooze(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    until: String,
) -> Result<UndoToken, DispositionError> {
    snooze_with(&db, &pr_id, &until)
}

/// Pins a PR (database only; never starts gh).
#[tauri::command]
#[specta::specta]
pub fn pin(db: State<'_, Arc<Db>>, pr_id: String) -> Result<UndoToken, DispositionError> {
    pin_with(&db, &pr_id)
}

/// Unpins a PR (database only; never starts gh).
#[tauri::command]
#[specta::specta]
pub fn unpin(db: State<'_, Arc<Db>>, pr_id: String) -> Result<UndoToken, DispositionError> {
    unpin_with(&db, &pr_id)
}

/// Undoes an action from its token (database only; never starts gh).
#[tauri::command]
#[specta::specta]
pub fn undo(db: State<'_, Arc<Db>>, token: UndoToken) -> Result<UndoToken, DispositionError> {
    undo_with(&db, token)
}

#[cfg(test)]
#[path = "disposition_tests.rs"]
mod disposition_tests;
