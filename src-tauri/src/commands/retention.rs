//! N11 (#175): daily retention job. Deletes PRs closed or merged more than
//! `retention_days` ago (cascading their remote data) and any `pr_local_state`
//! row left without a PR. `retention_days` is persisted in the `setting`
//! table as JSON, like every other setting, and defaults to 30.

use std::sync::Arc;
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension};

use crate::db::{Db, DbResult};

/// The `setting` key that holds the retention window in days.
pub const RETENTION_DAYS_KEY: &str = "retention_days";
/// Retention window used when none is stored or the stored one is unreadable.
pub const DEFAULT_RETENTION_DAYS: u32 = 30;
/// How often the job runs.
pub const RETENTION_PERIOD: Duration = Duration::from_secs(24 * 60 * 60);

/// What one retention pass removed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RetentionReport {
    pub prs_deleted: usize,
    pub local_state_deleted: usize,
}

/// Reads `retention_days`; a missing or unparseable value yields the default.
pub fn load_retention_days(conn: &Connection) -> DbResult<u32> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM setting WHERE key = ?1",
            [RETENTION_DAYS_KEY],
            |r| r.get(0),
        )
        .optional()?;
    Ok(raw
        .and_then(|s| serde_json::from_str::<u32>(&s).ok())
        .unwrap_or(DEFAULT_RETENTION_DAYS))
}

/// Persists `retention_days`.
pub fn save_retention_days(conn: &Connection, days: u32) -> DbResult<()> {
    conn.execute(
        "INSERT INTO setting (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        rusqlite::params![RETENTION_DAYS_KEY, serde_json::to_string(&days)?],
    )?;
    Ok(())
}

/// One retention pass as of `now` (ISO-8601), in a single transaction.
/// A closed or merged PR is aged from `merged_at`, else `closed_at`, else
/// its last remote update. Open PRs are never deleted.
pub fn run_retention(conn: &mut Connection, now: &str, days: u32) -> DbResult<RetentionReport> {
    let tx = conn.transaction()?;
    let prs_deleted = tx.execute(
        "DELETE FROM pull_request
         WHERE state IN ('CLOSED', 'MERGED')
           AND julianday(coalesce(merged_at, closed_at, remote_updated_at))
               < julianday(?1) - ?2",
        rusqlite::params![now, days],
    )?;
    let local_state_deleted = tx.execute(
        "DELETE FROM pr_local_state
         WHERE pr_id NOT IN (SELECT node_id FROM pull_request)",
        [],
    )?;
    tx.commit()?;
    Ok(RetentionReport {
        prs_deleted,
        local_state_deleted,
    })
}

/// One pass on the app database with the stored `retention_days`.
pub fn run_retention_with(db: &Db, now: &str) -> DbResult<RetentionReport> {
    db.write(|conn| {
        let days = load_retention_days(conn)?;
        run_retention(conn, now, days)
    })
}

/// Starts the daily job: one pass now, then one every `RETENTION_PERIOD`.
pub fn start_daily_retention(db: Arc<Db>) {
    tauri::async_runtime::spawn(async move {
        loop {
            let db_pass = Arc::clone(&db);
            let result = tauri::async_runtime::spawn_blocking(move || {
                run_retention_with(&db_pass, &crate::db::writers::now_iso())
            })
            .await;
            match result {
                Ok(Ok(report)) => tracing::info!(
                    prs_deleted = report.prs_deleted,
                    local_state_deleted = report.local_state_deleted,
                    "retention pass"
                ),
                Ok(Err(error)) => tracing::warn!(%error, "retention pass failed"),
                Err(_) => tracing::warn!("retention pass panicked"),
            }
            tokio::time::sleep(RETENTION_PERIOD).await;
        }
    });
}
