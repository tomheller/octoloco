//! Inbox queries (I9, I13): `inbox_list(filter)` and `inbox_counts()` over
//! `v_inbox` and `pr_derived`.
//!
//! Buckets:
//! * **Needs me** / **Waiting**: rows visible in `v_inbox` (open, repo not
//!   ignored or archived, in the inbox or resurfaced) by `pr_derived.bucket`.
//! * **Pinned**: every open, derived PR that is pinned, whatever its
//!   disposition (pin is independent of disposition).
//! * **Done**: open PRs marked DONE that have not resurfaced.
//!
//! Pinned rows sort first within every bucket, then by urgency, then most
//! recently updated. `v_inbox` compares against the one-row `me` table, so
//! each query sets it and reads in one transaction on the given (writer)
//! connection, as `db::inbox_ids_on_writer` does.
//!
//! Each row also carries its repo's full name and the stored CI state,
//! review decision and size of the PR; a value not stored stays `None`
//! (an empty stored string reads as `None` too), never `""` or `0`. These
//! columns are read leniently (the table is not STRICT): a CI state or
//! review decision that is blank by derive's own unknown rule (`str::trim`
//! leaves nothing) or not text reads as `None`, and a size that is not an
//! integer reads as `None`, so one bad row never fails the whole inbox.

use rusqlite::types::ValueRef;
use rusqlite::{Connection, Row};

use crate::db::{DbError, DbResult};

/// The four inbox lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboxBucket {
    NeedsMe,
    Pinned,
    Waiting,
    Done,
    Snoozed,
}

/// What to list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboxFilter {
    pub bucket: InboxBucket,
    /// Only PRs in this repo (`repo.id`).
    pub repo_id: Option<i64>,
}

impl InboxFilter {
    pub fn bucket(bucket: InboxBucket) -> Self {
        Self {
            bucket,
            repo_id: None,
        }
    }
}

/// One listed PR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboxItem {
    pub node_id: String,
    pub repo_id: i64,
    pub number: i64,
    pub title: String,
    pub url: String,
    pub author_login: Option<String>,
    pub is_draft: bool,
    pub my_role: String,
    /// `pr_derived.bucket`: NEEDS_ME or WAITING.
    pub bucket: String,
    pub reason: String,
    pub urgency: i64,
    pub is_stale: bool,
    pub pinned: bool,
    pub disposition: String,
    pub remote_updated_at: String,
    /// Shown in the inbox now (in `v_inbox`).
    pub visible: bool,
    /// `repo.full_name` of the PR's own repo ("org/name").
    pub repo_full_name: String,
    /// `pull_request.ci_state` (SUCCESS, FAILURE, PENDING, ERROR); `None`
    /// when not stored.
    pub ci_state: Option<String>,
    /// `pull_request.review_decision` (APPROVED, CHANGES_REQUESTED,
    /// REVIEW_REQUIRED); `None` when not stored.
    pub review_decision: Option<String>,
    /// Lines added; `None` when not stored (distinct from `Some(0)`).
    pub additions: Option<i64>,
    /// Lines deleted; `None` when not stored (distinct from `Some(0)`).
    pub deletions: Option<i64>,
}

/// How many PRs each list holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InboxCounts {
    pub needs_me: usize,
    pub pinned: usize,
    pub waiting: usize,
    pub done: usize,
    pub snoozed: usize,
}

/// The lists an item belongs to (pure; one item may be in two, e.g. a
/// pinned Needs-me PR is in Needs me and Pinned).
pub fn buckets_of(item: &InboxItem) -> Vec<InboxBucket> {
    let mut out = Vec::new();
    if item.visible && item.bucket == "NEEDS_ME" {
        out.push(InboxBucket::NeedsMe);
    }
    if item.pinned {
        out.push(InboxBucket::Pinned);
    }
    if item.visible && item.bucket == "WAITING" {
        out.push(InboxBucket::Waiting);
    }
    if !item.visible && item.disposition == "DONE" {
        out.push(InboxBucket::Done);
    }
    if !item.visible && item.disposition == "SNOOZED" {
        out.push(InboxBucket::Snoozed);
    }
    out
}

/// A stored integer, or `None` for NULL or any non-integer value.
fn lenient_int(r: &Row, i: usize) -> rusqlite::Result<Option<i64>> {
    Ok(match r.get_ref(i)? {
        ValueRef::Integer(n) => Some(n),
        _ => None,
    })
}

/// Stored text as written, or `None` when it is not text or is blank by
/// derive's unknown rule (`derive::ci_state`: `trim()` leaves nothing).
fn known_text(r: &Row, i: usize) -> rusqlite::Result<Option<String>> {
    Ok(match r.get_ref(i)? {
        ValueRef::Text(b) => std::str::from_utf8(b)
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned),
        _ => None,
    })
}

fn item(r: &Row) -> rusqlite::Result<InboxItem> {
    Ok(InboxItem {
        node_id: r.get(0)?,
        repo_id: r.get(1)?,
        number: r.get(2)?,
        title: r.get(3)?,
        url: r.get(4)?,
        author_login: r.get(5)?,
        is_draft: r.get(6)?,
        my_role: r.get(7)?,
        bucket: r.get(8)?,
        reason: r.get(9)?,
        urgency: r.get(10)?,
        is_stale: r.get(11)?,
        pinned: r.get(12)?,
        disposition: r.get(13)?,
        remote_updated_at: r.get(14)?,
        visible: r.get(15)?,
        repo_full_name: r.get(16)?,
        ci_state: known_text(r, 17)?,
        review_decision: known_text(r, 18)?,
        additions: lenient_int(r, 19)?,
        deletions: lenient_int(r, 20)?,
    })
}

/// Every open, derived, non-ignored PR with its visibility, in list order.
fn all_items(conn: &mut Connection, me: &str) -> DbResult<Vec<InboxItem>> {
    if me.trim().is_empty() {
        return Err(DbError::MissingMe);
    }
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO me (id, login) VALUES (1, ?1)
         ON CONFLICT(id) DO UPDATE SET login = excluded.login",
        [me.trim()],
    )?;
    let items = {
        let mut stmt = tx.prepare(
            "SELECT pr.node_id, pr.repo_id, pr.number, pr.title, pr.url, pr.author_login,
                    pr.is_draft, d.my_role, d.bucket, d.reason, d.urgency, d.is_stale,
                    COALESCE(l.pinned, 0), COALESCE(l.disposition, 'INBOX'),
                    pr.remote_updated_at,
                    pr.node_id IN (SELECT node_id FROM v_inbox),
                    r.full_name, pr.ci_state, pr.review_decision,
                    pr.additions, pr.deletions
             FROM pull_request pr
             JOIN pr_derived d ON d.pr_id = pr.node_id
             JOIN repo r ON r.id = pr.repo_id AND r.is_ignored = 0 AND r.is_archived = 0
             LEFT JOIN pr_local_state l ON l.pr_id = pr.node_id
             WHERE pr.state = 'OPEN' AND d.bucket <> 'IGNORED'
               AND (pr.is_draft = 0 OR COALESCE(l.pinned, 0) = 1
                    OR (SELECT value FROM setting WHERE key = 'hide_drafts') IS NOT 'true')
             ORDER BY COALESCE(l.pinned, 0) DESC, d.urgency DESC,
                      pr.remote_updated_at DESC, pr.node_id",
        )?;
        let rows = stmt.query_map([], item)?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    tx.commit()?;
    Ok(items)
}

/// The PRs in `filter.bucket` for `me`, pinned first, then by urgency and
/// most recent update.
pub fn inbox_list(
    conn: &mut Connection,
    me: &str,
    filter: &InboxFilter,
) -> DbResult<Vec<InboxItem>> {
    Ok(all_items(conn, me)?
        .into_iter()
        .filter(|i| filter.repo_id.is_none_or(|r| r == i.repo_id))
        .filter(|i| buckets_of(i).contains(&filter.bucket))
        .collect())
}

/// How many PRs each list holds for `me`.
pub fn inbox_counts(conn: &mut Connection, me: &str) -> DbResult<InboxCounts> {
    let mut c = InboxCounts::default();
    for i in all_items(conn, me)? {
        for b in buckets_of(&i) {
            match b {
                InboxBucket::NeedsMe => c.needs_me += 1,
                InboxBucket::Pinned => c.pinned += 1,
                InboxBucket::Waiting => c.waiting += 1,
                InboxBucket::Done => c.done += 1,
                InboxBucket::Snoozed => c.snoozed += 1,
            }
        }
    }
    Ok(c)
}
