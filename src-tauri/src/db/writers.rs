//! Writers for `my_team` and `rate_limit_log`. Plain row types; no gh types.

use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::Connection;

use super::{Db, DbResult};

#[cfg(test)]
mod writers_tests;

/// A team the viewer belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MyTeamRow {
    pub org_login: String,
    pub team_slug: String,
}

/// One rate-limit sample for a resource (`graphql`, `core`, `search`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RateSampleRow {
    pub resource: String,
    pub remaining: i64,
    pub limit_total: i64,
    pub reset_epoch_secs: i64,
}

/// Converts epoch seconds to ISO-8601 UTC (`YYYY-MM-DDTHH:MM:SSZ`).
pub fn epoch_to_iso(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Civil-from-days (Howard Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

pub(crate) fn now_iso() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
    epoch_to_iso(secs)
}

/// Replaces the whole `my_team` set in one transaction.
pub fn replace_my_teams(
    conn: &Connection,
    teams: &[MyTeamRow],
    refreshed_at: &str,
) -> DbResult<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute("DELETE FROM my_team", [])?;
    {
        let mut stmt = tx.prepare(
            "INSERT OR REPLACE INTO my_team (org_login, team_slug, refreshed_at) VALUES (?1, ?2, ?3)",
        )?;
        for t in teams {
            stmt.execute(rusqlite::params![t.org_login, t.team_slug, refreshed_at])?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// Inserts one `rate_limit_log` row per sample, all in one transaction.
pub fn log_rate_limits(
    conn: &Connection,
    samples: &[RateSampleRow],
    sampled_at: &str,
) -> DbResult<()> {
    let tx = conn.unchecked_transaction()?;
    {
        let mut stmt = tx.prepare(
            "INSERT INTO rate_limit_log (sampled_at, resource, remaining, limit_total, reset_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for s in samples {
            stmt.execute(rusqlite::params![
                sampled_at,
                s.resource,
                s.remaining,
                s.limit_total,
                epoch_to_iso(s.reset_epoch_secs)
            ])?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// Replaces one account's teams (other accounts' rows are left alone).
pub fn replace_account_teams(
    conn: &Connection,
    account_login: &str,
    teams: &[MyTeamRow],
    refreshed_at: &str,
) -> DbResult<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "DELETE FROM my_team WHERE lower(account_login) = lower(?1)",
        [account_login],
    )?;
    {
        let mut stmt = tx.prepare(
            "INSERT OR REPLACE INTO my_team (account_login, org_login, team_slug, refreshed_at)
             VALUES (?1, ?2, ?3, ?4)",
        )?;
        for t in teams {
            stmt.execute(rusqlite::params![
                account_login,
                t.org_login,
                t.team_slug,
                refreshed_at
            ])?;
        }
    }
    tx.commit()?;
    Ok(())
}

impl Db {
    /// Replaces one account's teams, through the writer connection.
    pub fn replace_account_teams(&self, account_login: &str, teams: &[MyTeamRow]) -> DbResult<()> {
        let now = now_iso();
        self.write(|c| replace_account_teams(c, account_login, teams, &now))
    }

    /// Replaces the viewer's teams, through the writer connection.
    pub fn replace_my_teams(&self, teams: &[MyTeamRow]) -> DbResult<()> {
        let now = now_iso();
        self.write(|c| replace_my_teams(c, teams, &now))
    }

    /// Logs rate-limit samples, through the writer connection.
    pub fn log_rate_limits(&self, samples: &[RateSampleRow]) -> DbResult<()> {
        let now = now_iso();
        self.write(|c| log_rate_limits(c, samples, &now))
    }
}
