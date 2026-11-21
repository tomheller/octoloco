//! The latest gh check result (R4), one row in `gh_status`. Plain row
//! types: the db layer does not depend on gh types. A failed check keeps
//! only its typed error code; every text field is allow-listed, and values
//! shaped like a GitHub credential are refused. Refusals name the field,
//! never the value.

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::detail::is_timestamp;
use super::discovery::is_account_login;
use super::sync_state::is_error_code;
use super::{Db, DbError, DbResult};

/// Most scopes or rate-limit samples stored.
const MAX_ITEMS: usize = 64;
/// Longest scope or resource name stored, in bytes.
const MAX_NAME_LEN: usize = 64;

/// One rate-limit sample.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateLimitRow {
    pub resource: String,
    pub remaining: u32,
    pub limit: u32,
    pub reset: u32,
}

/// The stored gh check result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GhStatusRow {
    pub installed: bool,
    pub authenticated: bool,
    pub user_login: Option<String>,
    pub scopes: Vec<String>,
    pub has_read_org: bool,
    pub rate_limits: Vec<RateLimitRow>,
    pub checked_at: String,
    /// A short typed code such as `NotAuthenticated`; `None` on success.
    pub error_code: Option<String>,
}

fn refuse(field: &'static str, why: &'static str) -> DbError {
    DbError::InvalidGhStatus { field, why }
}

/// GitHub token prefixes. A text field starting with one is refused where
/// it is not a login; anywhere one is followed by [`TOKEN_MIN_BODY`] token
/// characters, the field is refused whatever it is.
pub(super) const CREDENTIAL_PREFIXES: [&str; 6] =
    ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"];
/// Token characters after a prefix that make a value look like a real token.
const TOKEN_MIN_BODY: usize = 20;

/// True for strings that start with a GitHub token prefix, in any case.
fn looks_like_credential(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    CREDENTIAL_PREFIXES.iter().any(|p| l.starts_with(p))
}

/// True when `s` holds a real-looking GitHub token anywhere: a prefix (any
/// case) followed by at least [`TOKEN_MIN_BODY`] of `[A-Za-z0-9_]`. Short
/// EMU logins such as `ghs_q9z8` (D8) do not match.
fn holds_token(s: &str) -> bool {
    let l = s.to_ascii_lowercase().into_bytes();
    (0..l.len()).any(|i| {
        CREDENTIAL_PREFIXES.iter().any(|p| {
            l[i..].starts_with(p.as_bytes())
                && l[i + p.len()..]
                    .iter()
                    .take_while(|b| b.is_ascii_alphanumeric() || **b == b'_')
                    .count()
                    >= TOKEN_MIN_BODY
        })
    })
}

/// Scope and resource names: lower-case ASCII letters, digits, '_', ':'
/// and '-', starting with a letter, at most [`MAX_NAME_LEN`] bytes.
fn is_name(s: &str) -> bool {
    s.len() <= MAX_NAME_LEN
        && s.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_:-".contains(&b))
        && !looks_like_credential(s)
        && !holds_token(s)
}

fn check(row: &GhStatusRow) -> DbResult<()> {
    if !is_timestamp(&row.checked_at) || holds_token(&row.checked_at) {
        return Err(refuse("checked_at", "not a timestamp"));
    }
    if let Some(code) = &row.error_code
        && (!is_error_code(code) || looks_like_credential(code) || holds_token(code))
    {
        return Err(refuse("error_code", "not a short error code"));
    }
    if let Some(login) = &row.user_login
        && (!is_account_login(login) || holds_token(login))
    {
        return Err(refuse("user_login", "not a GitHub login"));
    }
    if row.scopes.len() > MAX_ITEMS || !row.scopes.iter().all(|s| is_name(s)) {
        return Err(refuse("scopes", "not a list of scope names"));
    }
    if row.rate_limits.len() > MAX_ITEMS || !row.rate_limits.iter().all(|r| is_name(&r.resource)) {
        return Err(refuse("rate_limits", "not a list of rate-limit samples"));
    }
    Ok(())
}

/// Replaces the stored gh check result with `row`. Every field is checked
/// before anything is written. When `row.error_code` is set, only the code,
/// the flags and `checked_at` are kept: login, scopes and rate limits are
/// dropped.
pub fn store_gh_status(conn: &Connection, row: &GhStatusRow) -> DbResult<()> {
    check(row)?;
    let failed = row.error_code.is_some();
    let empty: &[String] = &[];
    let no_limits: &[RateLimitRow] = &[];
    let (login, scopes, limits) = if failed {
        (None, empty, no_limits)
    } else {
        (
            row.user_login.as_deref().map(str::to_ascii_lowercase),
            row.scopes.as_slice(),
            row.rate_limits.as_slice(),
        )
    };
    conn.execute(
        "INSERT INTO gh_status (id, installed, authenticated, user_login, scopes,
             has_read_org, rate_limits, checked_at, error_code)
         VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(id) DO UPDATE SET
           installed = excluded.installed,
           authenticated = excluded.authenticated,
           user_login = excluded.user_login,
           scopes = excluded.scopes,
           has_read_org = excluded.has_read_org,
           rate_limits = excluded.rate_limits,
           checked_at = excluded.checked_at,
           error_code = excluded.error_code",
        params![
            row.installed,
            row.authenticated,
            login,
            serde_json::to_string(scopes)?,
            row.has_read_org && !failed,
            serde_json::to_string(limits)?,
            row.checked_at,
            row.error_code,
        ],
    )?;
    Ok(())
}

/// The stored gh check result, or `None` when no check was stored.
pub fn load_gh_status(conn: &Connection) -> DbResult<Option<GhStatusRow>> {
    let raw = conn
        .query_row(
            "SELECT installed, authenticated, user_login, scopes, has_read_org,
                    rate_limits, checked_at, error_code
             FROM gh_status WHERE id = 1",
            [],
            |r| {
                Ok((
                    r.get::<_, bool>(0)?,
                    r.get::<_, bool>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, bool>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, Option<String>>(7)?,
                ))
            },
        )
        .optional()?;
    let Some((installed, authenticated, user_login, scopes, has_read_org, limits, at, code)) = raw
    else {
        return Ok(None);
    };
    Ok(Some(GhStatusRow {
        installed,
        authenticated,
        user_login,
        scopes: serde_json::from_str(&scopes)?,
        has_read_org,
        rate_limits: serde_json::from_str(&limits)?,
        checked_at: at,
        error_code: code,
    }))
}

impl Db {
    /// [`store_gh_status`] on the writer connection.
    pub fn store_gh_status(&self, row: &GhStatusRow) -> DbResult<()> {
        self.write(|c| store_gh_status(c, row))
    }

    /// [`load_gh_status`] on a read connection.
    pub fn gh_status(&self) -> DbResult<Option<GhStatusRow>> {
        self.read(load_gh_status)
    }
}

#[cfg(test)]
#[path = "gh_status_tests.rs"]
mod gh_status_tests;
