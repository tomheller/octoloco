//! N11 (#188): the retention job's schedule. The job runs once when the app
//! starts and again every 24 hours. The scheduled and manual paths both call
//! [`run_retention_pass`], which delegates to the one retention rule in
//! `retention.rs`, so the rules live in one place.

use std::time::Duration;

use crate::commands::retention::{RetentionReport, run_retention_with};
use crate::commands::triggers::Sleeper;
use crate::db::{Db, DbResult, writers::now_iso};

/// How long the job waits between passes after the one at app start.
pub const RETENTION_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// One pass as the manual path runs it: the stored window, as of now.
pub fn run_retention_pass(db: &Db) -> DbResult<RetentionReport> {
    run_retention_with(db, &now_iso())
}

/// Runs `job` once at once, then after each 24-hour sleep, until the
/// sleeper says stop. A failed pass is logged and the schedule carries on.
pub async fn run_daily<J, S>(job: J, sleeper: S)
where
    J: Fn() -> DbResult<RetentionReport>,
    S: Sleeper,
{
    loop {
        if let Err(e) = job() {
            tracing::warn!(error = %e, "retention pass failed; schedule continues");
        }
        if !sleeper.sleep(RETENTION_EVERY).await {
            break;
        }
    }
}
