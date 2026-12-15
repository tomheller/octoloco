//! Which stored PRs one gh client may fetch. With extra accounts enabled,
//! every PR is fetched by the account that owns its org: the primary client
//! takes PRs of accounts that are not enabled extras, and each enabled extra
//! takes its own, so no call is ever made with the wrong account's token.

use crate::db::DbResult;
use rusqlite::{Connection, OptionalExtension};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Every PR (one client, the single-account case).
    All,
    /// PRs of accounts that are not enabled extras.
    Primary,
    /// PRs of one enabled extra account (`account.id`).
    Account(i64),
    /// PRs of the one account gh is active as (`account.id`, or -1 when it has
    /// no row yet), when that account is not an enabled extra. Used when gh's
    /// active account is known, so the primary client never fetches PRs of
    /// another account that merely is not enabled.
    ActiveOnly(i64),
}

/// True when `scope` covers the PR. A PR with no owning account is covered
/// by `All` and `Primary` only.
pub fn covers(conn: &Connection, scope: Scope, pr_id: &str) -> DbResult<bool> {
    if scope == Scope::All {
        return Ok(true);
    }
    let owner: Option<(i64, i64)> = conn
        .query_row(
            "SELECT a.id, a.enabled FROM pull_request pr
             JOIN repo r ON r.id = pr.repo_id
             JOIN org o ON o.id = r.org_id
             JOIN account a ON a.id = o.account_id
             WHERE pr.node_id = ?1",
            [pr_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(match (scope, owner) {
        (Scope::All, _) => true,
        (Scope::Primary, None) => true,
        (Scope::Primary, Some((_, enabled))) => enabled == 0,
        (Scope::Account(_), None) => false,
        (Scope::Account(id), Some((a, enabled))) => a == id && enabled == 1,
        (Scope::ActiveOnly(_), None) => false,
        (Scope::ActiveOnly(id), Some((a, enabled))) => a == id && enabled == 0,
    })
}

/// Keeps the ids `scope` covers, in order.
pub fn retain_covered(conn: &Connection, scope: Scope, ids: Vec<String>) -> DbResult<Vec<String>> {
    if scope == Scope::All {
        return Ok(ids);
    }
    let mut out = Vec::new();
    for id in ids {
        if covers(conn, scope, &id)? {
            out.push(id);
        }
    }
    Ok(out)
}
