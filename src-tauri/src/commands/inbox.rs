//! Inbox commands (I1, I2, R4): `inbox_list` and `inbox_counts`.
//!
//! Both render from SQLite only: they read the stored viewer (the same
//! `me`-then-`account` login the `pr_derived` recompute hook derives
//! against) and answer through the inbox module's queries. Neither holds a
//! gh client or starts any process. The inbox queries set the one-row
//! `me` table that `v_inbox` compares against, so they run on the writer
//! connection (the read pool is `query_only`); the viewer lookup uses the
//! read pool. Failures cross IPC as typed codes only.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use crate::db::{Db, DbError};
use crate::inbox::{self, InboxBucket, InboxFilter};

/// Which inbox list to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum Bucket {
    NeedsMe,
    Pinned,
    Waiting,
    Done,
    Snoozed,
}

impl From<Bucket> for InboxBucket {
    fn from(b: Bucket) -> Self {
        match b {
            Bucket::NeedsMe => Self::NeedsMe,
            Bucket::Pinned => Self::Pinned,
            Bucket::Waiting => Self::Waiting,
            Bucket::Done => Self::Done,
            Bucket::Snoozed => Self::Snoozed,
        }
    }
}

/// One listed PR as the UI shows it (output only).
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct InboxRow {
    pub node_id: String,
    pub repo_id: i32,
    pub number: u32,
    pub title: String,
    pub url: String,
    pub author_login: Option<String>,
    pub is_draft: bool,
    pub my_role: String,
    /// NEEDS_ME or WAITING.
    pub bucket: String,
    /// The one primary reason.
    pub reason: String,
    pub urgency: i32,
    pub is_stale: bool,
    pub pinned: bool,
    pub disposition: String,
    pub remote_updated_at: String,
    /// Shown in the inbox now.
    pub visible: bool,
    /// The PR's own repo, "org/name".
    pub repo_full_name: String,
    /// SUCCESS, FAILURE, PENDING or ERROR; null when not stored.
    pub ci_state: Option<String>,
    /// APPROVED, CHANGES_REQUESTED or REVIEW_REQUIRED; null when not stored.
    pub review_decision: Option<String>,
    /// Lines added; null when not stored (distinct from 0).
    pub additions: Option<u32>,
    /// Lines deleted; null when not stored (distinct from 0).
    pub deletions: Option<u32>,
    /// `pull_request.head_sha`; null when not stored (U11).
    pub head_sha: Option<String>,
    /// `pr_local_state.last_viewed_sha`; null when the PR has no local
    /// state row or was never viewed (U11).
    pub last_viewed_sha: Option<String>,
    /// Count of `pr_event` rows after `pr_local_state.last_viewed_at`;
    /// null when the PR was never viewed, 0 when viewed and nothing new.
    #[specta(optional)]
    pub new_events_since_viewed: Option<u32>,
    /// The PR's label names, sorted; empty when it has none.
    #[specta(optional)]
    pub labels: Vec<String>,
    /// Estimated minutes to review, to the half minute; null when the PR is
    /// not review work (your own PR needing fixes, or waiting on others).
    #[specta(optional)]
    pub est_min: Option<f64>,
}

/// How many PRs each list holds (output only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Type)]
pub struct InboxTally {
    pub needs_me: u32,
    pub pinned: u32,
    pub waiting: u32,
    pub done: u32,
    pub snoozed: u32,
}

/// Why an inbox command failed. Codes only: never SQL text or logins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum InboxError {
    /// No viewer is stored yet (no account or `me` row); sign in and sync.
    MissingMe,
    /// Reading the local database failed.
    Database,
}

impl From<&DbError> for InboxError {
    fn from(e: &DbError) -> Self {
        match e {
            DbError::MissingMe => Self::MissingMe,
            _ => Self::Database,
        }
    }
}

fn db_err(e: DbError) -> InboxError {
    InboxError::from(&e)
}

fn small<T: TryFrom<i64>>(n: i64) -> Result<T, InboxError> {
    T::try_from(n).map_err(|_| InboxError::Database)
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

impl TryFrom<inbox::InboxItem> for InboxRow {
    type Error = InboxError;
    fn try_from(i: inbox::InboxItem) -> Result<Self, InboxError> {
        Ok(Self {
            node_id: i.node_id,
            repo_id: small(i.repo_id)?,
            number: small(i.number)?,
            title: i.title,
            url: i.url,
            author_login: i.author_login,
            is_draft: i.is_draft,
            my_role: i.my_role,
            bucket: i.bucket,
            reason: i.reason,
            urgency: small(i.urgency)?,
            is_stale: i.is_stale,
            pinned: i.pinned,
            disposition: i.disposition,
            remote_updated_at: i.remote_updated_at,
            visible: i.visible,
            repo_full_name: i.repo_full_name,
            ci_state: i.ci_state,
            review_decision: i.review_decision,
            additions: i.additions.map(small).transpose()?,
            deletions: i.deletions.map(small).transpose()?,
            head_sha: None,
            last_viewed_sha: None,
            new_events_since_viewed: None,
            labels: Vec::new(),
            est_min: None,
        })
    }
}

impl From<inbox::InboxCounts> for InboxTally {
    fn from(c: inbox::InboxCounts) -> Self {
        Self {
            needs_me: count(c.needs_me),
            pinned: count(c.pinned),
            waiting: count(c.waiting),
            done: count(c.done),
            snoozed: count(c.snoozed),
        }
    }
}

/// The stored viewer, exactly as the recompute hook reads it.
fn viewer(db: &Db) -> Result<String, InboxError> {
    db.read(inbox::store::stored_me)
        .map_err(db_err)?
        .filter(|m| !m.trim().is_empty())
        .ok_or(InboxError::MissingMe)
}

/// The PRs in `bucket` (optionally one repo) for the stored viewer, from
/// SQLite only.
pub fn inbox_list_with(
    db: &Db,
    bucket: Bucket,
    repo_id: Option<i32>,
) -> Result<Vec<InboxRow>, InboxError> {
    let me = viewer(db)?;
    let filter = InboxFilter {
        bucket: bucket.into(),
        repo_id: repo_id.map(i64::from),
    };
    let (items, shas, new_events, mut labels, estimates) = db
        .write(|c| {
            let items = inbox::inbox_list(c, &me, &filter)?;
            let shas = items
                .iter()
                .map(|i| shas_of(c, &i.node_id))
                .collect::<Result<Vec<_>, _>>()?;
            let new_events = new_events_since_viewed(c)?;
            let labels = labels_by_pr(c)?;
            let speed = crate::db::review_session::speed_factor(c)?;
            let estimates = items
                .iter()
                .zip(&shas)
                .map(|(i, (_, viewed))| {
                    super::session_plan::estimate_for(
                        c,
                        &i.node_id,
                        &super::session_plan::RowFacts {
                            reason: &i.reason,
                            additions: i.additions.and_then(|n| u32::try_from(n).ok()),
                            deletions: i.deletions.and_then(|n| u32::try_from(n).ok()),
                            viewed_before: viewed.is_some(),
                            author: i.author_login.as_deref(),
                        },
                        speed,
                    )
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok((items, shas, new_events, labels, estimates))
        })
        .map_err(db_err)?;
    items
        .into_iter()
        .zip(shas)
        .zip(estimates)
        .map(|((i, (head, viewed)), est)| {
            let mut row = InboxRow::try_from(i)?;
            row.head_sha = head;
            row.last_viewed_sha = viewed;
            row.new_events_since_viewed = new_events.get(&row.node_id).copied();
            row.labels = labels.remove(&row.node_id).unwrap_or_default();
            row.est_min = est;
            Ok(row)
        })
        .collect()
}

/// Every labelled PR's label names, sorted, in one query. PRs with no
/// labels are absent.
fn labels_by_pr(
    c: &rusqlite::Connection,
) -> Result<std::collections::HashMap<String, Vec<String>>, DbError> {
    let mut stmt = c.prepare(
        "SELECT pl.pr_id, l.name FROM pr_label pl JOIN label l ON l.id = pl.label_id
         ORDER BY pl.pr_id, l.name",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut out: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    for row in rows {
        let (id, name) = row?;
        out.entry(id).or_default().push(name);
    }
    Ok(out)
}

/// For every PR that has been viewed, the count of its events after
/// `last_viewed_at`, in one query. PRs never viewed are absent.
fn new_events_since_viewed(
    c: &rusqlite::Connection,
) -> Result<std::collections::HashMap<String, u32>, DbError> {
    let mut stmt = c.prepare(
        "SELECT l.pr_id, COUNT(e.id)
         FROM pr_local_state l
         LEFT JOIN pr_event e
           ON e.pr_id = l.pr_id AND e.occurred_at > l.last_viewed_at
         WHERE l.last_viewed_at IS NOT NULL
         GROUP BY l.pr_id",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
    let mut out = std::collections::HashMap::new();
    for row in rows {
        let (id, n) = row?;
        out.insert(id, u32::try_from(n).unwrap_or(u32::MAX));
    }
    Ok(out)
}

/// The PR's `pull_request.head_sha` and `pr_local_state.last_viewed_sha`
/// (U11); `None` when not stored, or when no local state row exists.
fn shas_of(
    c: &rusqlite::Connection,
    node_id: &str,
) -> Result<(Option<String>, Option<String>), DbError> {
    use rusqlite::OptionalExtension;
    Ok(c.query_row(
        "SELECT pr.head_sha, l.last_viewed_sha
         FROM pull_request pr
         LEFT JOIN pr_local_state l ON l.pr_id = pr.node_id
         WHERE pr.node_id = ?1",
        [node_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()?
    .unwrap_or((None, None)))
}

/// How many PRs each list holds for the stored viewer, from SQLite only.
pub fn inbox_counts_with(db: &Db) -> Result<InboxTally, InboxError> {
    let me = viewer(db)?;
    Ok(db
        .write(|c| inbox::inbox_counts(c, &me))
        .map_err(db_err)?
        .into())
}

/// Lists one inbox bucket (database only; never starts gh).
#[tauri::command]
#[specta::specta]
pub fn inbox_list(
    db: State<'_, Arc<Db>>,
    bucket: Bucket,
    repo_id: Option<i32>,
) -> Result<Vec<InboxRow>, InboxError> {
    inbox_list_with(&db, bucket, repo_id)
}

/// Counts every inbox bucket (database only; never starts gh).
#[tauri::command]
#[specta::specta]
pub fn inbox_counts(db: State<'_, Arc<Db>>) -> Result<InboxTally, InboxError> {
    inbox_counts_with(&db)
}

#[cfg(test)]
#[path = "inbox_tests.rs"]
mod inbox_tests;
