//! The viewer's orgs (S5, D6): store the orgs GitHub lists for the viewer,
//! list them with their `enabled` flag, and let the user toggle one.
//!
//! Only `enabled` orgs are synced, and the user picks them, so a newly
//! seen org is inserted with `enabled = 0` explicitly (the schema default
//! of 1 is never relied on). An org that already exists keeps its flag
//! (and its row) on every later upsert; orgs missing from a later viewer
//! list are left alone. Logins are GitHub logins: checked with the same
//! allow-list as participant logins ([`super::discovery::is_github_login`]),
//! stored folded to ASCII lower case, and matched case-insensitively, so
//! `Acme` and `acme` are one org (as in #23 / #28).

use rusqlite::{Connection, OptionalExtension, params};

use super::discovery::{is_account_login, is_github_login};
use super::{Db, DbError, DbResult};

/// GitHub host of the single v1 account.
const HOST: &str = "github.com";

/// One org row as the UI shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrgRow {
    pub id: i64,
    pub login: String,
    pub enabled: bool,
    /// The org row is the signed-in account's own namespace.
    pub personal: bool,
}

fn check_login(login: &str) -> DbResult<()> {
    if is_github_login(login) {
        Ok(())
    } else {
        Err(DbError::InvalidOrgLogin(login.chars().take(64).collect()))
    }
}

/// The account id for `me` on github.com, created (lower-cased) if absent.
/// `me` may be an Enterprise Managed User login (D8).
/// An existing row is matched case-insensitively and left as it is.
fn ensure_account(conn: &Connection, me: &str) -> DbResult<i64> {
    if me.trim().is_empty() {
        return Err(DbError::MissingMe);
    }
    if !is_account_login(me) {
        return Err(DbError::InvalidOrgLogin(me.chars().take(64).collect()));
    }
    let found: Option<i64> = conn
        .query_row(
            "SELECT id FROM account WHERE host = ?1 AND lower(login) = lower(?2)
             ORDER BY id LIMIT 1",
            params![HOST, me],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = found {
        return Ok(id);
    }
    conn.execute(
        "INSERT INTO account (host, login) VALUES (?1, ?2)",
        params![HOST, me.to_ascii_lowercase()],
    )?;
    Ok(conn.last_insert_rowid())
}

/// [`ensure_account`] for the accounts module.
pub(super) fn ensure_account_pub(conn: &Connection, login: &str) -> DbResult<i64> {
    ensure_account(conn, login)
}

/// Stores the viewer's orgs for account `me` in one transaction. Every
/// login (and `me`) is checked first; one bad login refuses the whole
/// batch and nothing is written. New orgs are inserted with `enabled = 0`;
/// existing ones (any case) are not touched. Duplicates in the batch
/// collapse to one row. Returns how many orgs were newly inserted.
pub fn upsert_viewer_orgs(conn: &mut Connection, me: &str, logins: &[&str]) -> DbResult<usize> {
    for login in logins {
        check_login(login)?;
    }
    let tx = conn.transaction()?;
    let account = ensure_account(&tx, me)?;
    let mut inserted = 0;
    for login in logins {
        let exists: Option<i64> = tx
            .query_row(
                "SELECT id FROM org WHERE account_id = ?1 AND lower(login) = lower(?2) LIMIT 1",
                params![account, login],
                |r| r.get(0),
            )
            .optional()?;
        // One account per org: an org another account already holds stays there.
        let held: bool = tx
            .query_row(
                "SELECT 1 FROM org WHERE account_id <> ?1 AND lower(login) = lower(?2) LIMIT 1",
                params![account, login],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .is_some();
        if exists.is_none() && !held {
            tx.execute(
                "INSERT INTO org (account_id, login, enabled) VALUES (?1, ?2, 0)",
                params![account, login.to_ascii_lowercase()],
            )?;
            inserted += 1;
        }
    }
    tx.commit()?;
    Ok(inserted)
}

/// Every org with its flag, ordered by login (case-insensitive), then id.
pub fn list_orgs(conn: &Connection) -> DbResult<Vec<OrgRow>> {
    // The account's own namespace sorts first, then by login.
    let mut stmt = conn.prepare(
        "SELECT o.id, o.login, o.enabled, lower(o.login) = lower(a.login)
         FROM org o JOIN account a ON a.id = o.account_id
         ORDER BY 4 DESC, o.login COLLATE NOCASE, o.id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(OrgRow {
            id: r.get(0)?,
            login: r.get(1)?,
            enabled: r.get::<_, i64>(2)? != 0,
            personal: r.get::<_, i64>(3)? != 0,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

/// Sets `enabled` on exactly one org, matched case-insensitively. Refuses
/// an unknown org, and a login that matches more than one row, without
/// changing anything.
pub fn set_org_enabled(conn: &mut Connection, login: &str, enabled: bool) -> DbResult<()> {
    let tx = conn.transaction()?;
    let n = tx.execute(
        "UPDATE org SET enabled = ?1 WHERE lower(login) = lower(?2)",
        params![i64::from(enabled), login],
    )?;
    match n {
        1 => Ok(tx.commit()?),
        0 => Err(DbError::UnknownOrg(login.chars().take(64).collect())),
        _ => Err(DbError::AmbiguousOrg(login.chars().take(64).collect())),
    }
}

impl Db {
    /// [`upsert_viewer_orgs`] on the writer connection.
    pub fn upsert_viewer_orgs(&self, me: &str, logins: &[&str]) -> DbResult<usize> {
        self.write(|c| upsert_viewer_orgs(c, me, logins))
    }

    /// [`list_orgs`] on a read connection (local database only).
    pub fn list_orgs(&self) -> DbResult<Vec<OrgRow>> {
        self.read(list_orgs)
    }

    /// [`set_org_enabled`] on the writer connection.
    pub fn set_org_enabled(&self, login: &str, enabled: bool) -> DbResult<()> {
        self.write(|c| set_org_enabled(c, login, enabled))
    }
}
