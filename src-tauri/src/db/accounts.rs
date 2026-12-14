//! Accounts the user turned on, and which account owns each org.
//!
//! An account row exists for every gh login the app has seen. `enabled`
//! marks an extra account the user opted into: its orgs sync as that account
//! and its PRs are judged with its login as "me" (see migration 0012).

use super::{Db, DbError, DbResult, orgs::ensure_account_pub};
use rusqlite::{Connection, OptionalExtension, params};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountRow {
    pub id: i64,
    pub login: String,
    pub enabled: bool,
    pub orgs: Vec<String>,
}

/// Every stored account with its flag and how many orgs it owns.
pub fn list_accounts(conn: &Connection) -> DbResult<Vec<AccountRow>> {
    let mut stmt = conn.prepare(
        "SELECT a.id, a.login, a.enabled,
                (SELECT group_concat(o.login, ',') FROM
                   (SELECT login FROM org WHERE account_id = a.id ORDER BY login COLLATE NOCASE) o)
         FROM account a ORDER BY a.id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(AccountRow {
            id: r.get(0)?,
            login: r.get(1)?,
            enabled: r.get::<_, i64>(2)? != 0,
            orgs: r
                .get::<_, Option<String>>(3)?
                .map(|s| s.split(',').map(str::to_string).collect())
                .unwrap_or_default(),
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

/// The account that owns an org: `(id, login, enabled)`.
pub fn org_account(conn: &Connection, org_id: i64) -> DbResult<Option<(i64, String, bool)>> {
    Ok(conn
        .query_row(
            "SELECT a.id, a.login, a.enabled FROM org o JOIN account a ON a.id = o.account_id
             WHERE o.id = ?1",
            [org_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0)),
        )
        .optional()?)
}

/// Turns an extra account on or off, creating its row when needed. Turning
/// it off also turns its orgs off, so nothing it owns is ever synced with
/// another account's credentials.
pub fn set_account_enabled(conn: &mut Connection, login: &str, enabled: bool) -> DbResult<()> {
    let tx = conn.transaction()?;
    let id = ensure_account_pub(&tx, login)?;
    tx.execute(
        "UPDATE account SET enabled = ?1 WHERE id = ?2",
        params![i64::from(enabled), id],
    )?;
    if !enabled {
        tx.execute("UPDATE org SET enabled = 0 WHERE account_id = ?1", [id])?;
    }
    tx.commit()?;
    Ok(())
}

/// Hands an org to another account (the user's choice when two accounts can
/// both see it). The org is turned off, because what it synced was fetched
/// as the previous owner; the user turns it on again.
pub fn set_org_account(conn: &mut Connection, org: &str, account: &str) -> DbResult<()> {
    let tx = conn.transaction()?;
    let acc = ensure_account_pub(&tx, account)?;
    let n = tx.execute(
        "UPDATE org SET account_id = ?1, enabled = 0
         WHERE lower(login) = lower(?2) AND account_id <> ?1",
        params![acc, org],
    )?;
    if n == 0 {
        let known: bool = tx
            .query_row(
                "SELECT 1 FROM org WHERE lower(login) = lower(?1)",
                [org],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .is_some();
        if !known {
            return Err(DbError::UnknownOrg(org.chars().take(64).collect()));
        }
    }
    tx.commit()?;
    Ok(())
}

impl Db {
    pub fn list_accounts(&self) -> DbResult<Vec<AccountRow>> {
        self.read(list_accounts)
    }
    pub fn org_account(&self, org_id: i64) -> DbResult<Option<(i64, String, bool)>> {
        self.read(|c| org_account(c, org_id))
    }
    pub fn set_account_enabled(&self, login: &str, enabled: bool) -> DbResult<()> {
        self.write(|c| set_account_enabled(c, login, enabled))
    }
    pub fn set_org_account(&self, org: &str, account: &str) -> DbResult<()> {
        self.write(|c| set_org_account(c, org, account))
    }
}
