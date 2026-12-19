//! D10: local history of time-boxed review sessions, and the personal speed
//! factor drawn from it. Local only: nothing here reaches GitHub, and the
//! table has no foreign key to `pull_request`.
//!
//! `est_min` is the *unscaled* estimate (speed 1.0), so the factor does not
//! compound on itself: factor = mean of `actual_min / est_min` over the most
//! recent finished PRs, clamped to 0.5 to 2.

use rusqlite::{Connection, params};

use super::detail::{is_node_id, is_timestamp};
use super::{DbError, DbResult};

/// PRs the factor looks back over.
pub const SAMPLE: usize = 50;
/// Finished PRs needed before the factor leaves 1.0.
pub const MIN_SAMPLES: usize = 3;
/// A PR left open longer than this is not a review time; it is ignored.
pub const MAX_ACTUAL_MIN: f64 = 180.0;
/// Most entries one call may record.
pub const MAX_ENTRIES: usize = 200;
/// Longest session id and reason, in bytes.
pub const MAX_TEXT: usize = 100;

/// How one PR of a session ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Done,
    Skipped,
}

impl Outcome {
    fn code(self) -> &'static str {
        match self {
            Self::Done => "DONE",
            Self::Skipped => "SKIPPED",
        }
    }
}

/// One PR worked in a session.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionEntry {
    pub pr_id: String,
    pub reason: String,
    /// The unscaled estimate, in minutes.
    pub est_min: f64,
    pub actual_min: f64,
    pub outcome: Outcome,
}

fn refuse(field: &'static str, why: &'static str) -> DbError {
    DbError::InvalidReviewSession { field, why }
}

fn finite_minutes(n: f64) -> bool {
    n.is_finite() && (0.0..=100_000.0).contains(&n)
}

fn check_text(field: &'static str, s: &str) -> DbResult<()> {
    if s.is_empty() || s.len() > MAX_TEXT || s.chars().any(char::is_control) {
        return Err(refuse(field, "empty, too long or has control characters"));
    }
    Ok(())
}

/// Records `entries` for `session_id`, all or none. Inputs are checked before
/// anything is written.
pub fn record_session(
    conn: &Connection,
    session_id: &str,
    entries: &[SessionEntry],
    finished_at: &str,
) -> DbResult<()> {
    check_text("session_id", session_id)?;
    if !is_timestamp(finished_at) {
        return Err(refuse("finished_at", "not a timestamp"));
    }
    if entries.len() > MAX_ENTRIES {
        return Err(refuse("entries", "too many"));
    }
    for e in entries {
        if !is_node_id(&e.pr_id) {
            return Err(refuse("pr_id", "not a node id"));
        }
        check_text("reason", &e.reason)?;
        if !finite_minutes(e.est_min) || e.est_min <= 0.0 {
            return Err(refuse("est_min", "not a positive number"));
        }
        if !finite_minutes(e.actual_min) {
            return Err(refuse("actual_min", "not a number of minutes"));
        }
    }
    let tx = conn.unchecked_transaction()?;
    for e in entries {
        tx.execute(
            "INSERT INTO review_session_pr
               (session_id, pr_id, reason, est_min, actual_min, outcome, finished_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                session_id,
                e.pr_id,
                e.reason,
                e.est_min,
                e.actual_min,
                e.outcome.code(),
                finished_at
            ],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// Mean of actual over estimated minutes for the last [`SAMPLE`] finished
/// PRs, clamped to 0.5 to 2; 1.0 until there are [`MIN_SAMPLES`]. Skipped
/// PRs, zero-minute rows and left-open rows do not count.
pub fn speed_factor(conn: &Connection) -> DbResult<f64> {
    let mut stmt = conn.prepare(
        "SELECT actual_min / est_min FROM review_session_pr
          WHERE outcome = 'DONE' AND actual_min > 0 AND actual_min <= ?1
          ORDER BY finished_at DESC, id DESC LIMIT ?2",
    )?;
    let ratios: Vec<f64> = stmt
        .query_map(params![MAX_ACTUAL_MIN, SAMPLE as i64], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    if ratios.len() < MIN_SAMPLES {
        return Ok(1.0);
    }
    let mean = ratios.iter().sum::<f64>() / ratios.len() as f64;
    Ok(mean.clamp(0.5, 2.0))
}

/// Finished PRs the factor currently rests on.
pub fn sample_count(conn: &Connection) -> DbResult<usize> {
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM (
           SELECT 1 FROM review_session_pr
            WHERE outcome = 'DONE' AND actual_min > 0 AND actual_min <= ?1
            ORDER BY finished_at DESC, id DESC LIMIT ?2)",
        params![MAX_ACTUAL_MIN, SAMPLE as i64],
        |r| r.get(0),
    )?;
    Ok(usize::try_from(n).unwrap_or(0))
}
