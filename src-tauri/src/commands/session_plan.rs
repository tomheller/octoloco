//! `plan_review_session` (U46-U48): reads the PRs waiting on you from SQLite,
//! gathers what the planner needs (sizes, request times, who asked), and
//! returns the plan. No gh, no writes.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rusqlite::Connection;
use tauri::State;

use super::inbox::{Bucket, InboxError, InboxRow, inbox_list_with};
use crate::db::pr_files::load_pr_files;
use crate::db::{Db, DbError};
use crate::inbox::session_plan::{
    Candidate, FileStat, SessionOrder, SessionPlan, estimate_minutes, plan, round_half,
};
use crate::inbox::store::stored_me;

fn db_err(e: DbError) -> InboxError {
    InboxError::from(&e)
}

/// Facts about one PR that the inbox row does not carry.
#[derive(Default)]
struct Extras {
    files: Vec<FileStat>,
    files_total: Option<u32>,
    requested_at: Option<String>,
    direct_request: bool,
}

fn extras(c: &Connection, me: &str, ids: &[&str]) -> Result<HashMap<String, Extras>, DbError> {
    let mut out: HashMap<String, Extras> = HashMap::new();
    for id in ids {
        let files = load_pr_files(c, id)?
            .into_iter()
            .map(|f| FileStat {
                path: f.path,
                additions: f.additions,
                deletions: f.deletions,
            })
            .collect();
        let mut e = Extras {
            files,
            ..Extras::default()
        };
        let total: Option<i64> = c.query_row(
            "SELECT changed_files FROM pull_request WHERE node_id = ?1",
            [id],
            |r| r.get(0),
        )?;
        e.files_total = total.and_then(|t| u32::try_from(t).ok());
        e.requested_at = c.query_row(
            "SELECT MAX(occurred_at) FROM pr_event WHERE pr_id = ?1 AND kind = 'REVIEW_REQUESTED'",
            [id],
            |r| r.get(0),
        )?;
        let direct: i64 = c.query_row(
            "SELECT COUNT(*) FROM pr_participant
              WHERE pr_id = ?1 AND role = 'REVIEW_REQUESTED' AND is_team = 0
                AND lower(login) = lower(?2)",
            rusqlite::params![id, me],
            |r| r.get(0),
        )?;
        e.direct_request = direct > 0;
        out.insert((*id).to_string(), e);
    }
    Ok(out)
}

/// The review estimate shown on a PR, in minutes to the half: `None` for a PR
/// that is not review work. Reads only the stored sizes.
pub fn estimate_for(
    c: &Connection,
    id: &str,
    reason: &str,
    additions: Option<u32>,
    deletions: Option<u32>,
    viewed_before: bool,
    author: Option<&str>,
) -> Result<Option<f64>, DbError> {
    if !crate::inbox::session_plan::is_review_work(reason) {
        return Ok(None);
    }
    let files: Vec<FileStat> = load_pr_files(c, id)?
        .into_iter()
        .map(|f| FileStat {
            path: f.path,
            additions: f.additions,
            deletions: f.deletions,
        })
        .collect();
    let total: Option<i64> = c.query_row(
        "SELECT changed_files FROM pull_request WHERE node_id = ?1",
        [id],
        |r| r.get(0),
    )?;
    let truncated = total
        .and_then(|t| usize::try_from(t).ok())
        .is_some_and(|t| t > files.len());
    let cand = Candidate {
        pr_id: id.to_string(),
        repo_full_name: String::new(),
        number: 0,
        title: String::new(),
        reason: reason.to_string(),
        bucket: "NEEDS_ME".into(),
        is_draft: false,
        my_role: String::new(),
        files,
        files_truncated: truncated,
        additions,
        deletions,
        waiting_hours: None,
        direct_request: false,
        pinned: false,
        is_stale: false,
        ci_state: None,
        viewed_before,
        author_is_bot: author.is_some_and(|a| a.to_ascii_lowercase().ends_with("[bot]")),
    };
    Ok(estimate_minutes(&cand, 1.0).map(round_half))
}

fn hours_between(from: &str, now: &str) -> Option<f64> {
    let a = super::sync::iso_to_epoch(from)?;
    let b = super::sync::iso_to_epoch(now)?;
    Some((b - a) as f64 / 3600.0)
}

fn candidate(row: &InboxRow, x: Extras, now: &str) -> Candidate {
    let truncated = x
        .files_total
        .is_some_and(|t| usize::try_from(t).unwrap_or(usize::MAX) > x.files.len());
    // Waiting since the review was asked for, else since the PR last moved.
    let since = x.requested_at.as_deref().unwrap_or(&row.remote_updated_at);
    Candidate {
        pr_id: row.node_id.clone(),
        repo_full_name: row.repo_full_name.clone(),
        number: row.number,
        title: row.title.clone(),
        reason: row.reason.clone(),
        bucket: row.bucket.clone(),
        is_draft: row.is_draft,
        my_role: row.my_role.clone(),
        files: x.files,
        files_truncated: truncated,
        additions: row.additions,
        deletions: row.deletions,
        waiting_hours: hours_between(since, now),
        direct_request: x.direct_request,
        pinned: row.pinned,
        is_stale: row.is_stale,
        ci_state: row.ci_state.clone(),
        viewed_before: row.last_viewed_sha.is_some(),
        author_is_bot: row
            .author_login
            .as_deref()
            .is_some_and(|a| a.to_ascii_lowercase().ends_with("[bot]")),
    }
}

/// The plan for `budget_min` minutes as of `now`, with your `speed` factor.
pub fn plan_review_session_with(
    db: &Db,
    budget_min: u32,
    order: SessionOrder,
    speed: f64,
    now: &str,
) -> Result<SessionPlan, InboxError> {
    let rows = inbox_list_with(db, Bucket::NeedsMe, None)?;
    let me = db
        .read(stored_me)
        .map_err(db_err)?
        .filter(|m| !m.trim().is_empty())
        .ok_or(InboxError::MissingMe)?;
    let mut seen = HashSet::new();
    let rows: Vec<&InboxRow> = rows
        .iter()
        .filter(|r| seen.insert(r.node_id.clone()))
        .collect();
    let ids: Vec<&str> = rows.iter().map(|r| r.node_id.as_str()).collect();
    let mut by_id = db.read(|c| extras(c, &me, &ids)).map_err(db_err)?;
    let candidates: Vec<Candidate> = rows
        .iter()
        .map(|r| candidate(r, by_id.remove(&r.node_id).unwrap_or_default(), now))
        .collect();
    Ok(plan(&candidates, budget_min, order, speed))
}

/// Plans a time-boxed review session of `budget_minutes`.
#[tauri::command]
#[specta::specta]
pub fn plan_review_session(
    db: State<'_, Arc<Db>>,
    budget_minutes: u32,
    order: SessionOrder,
) -> Result<SessionPlan, InboxError> {
    // The personal speed factor arrives with the session history (D10).
    plan_review_session_with(
        &db,
        budget_minutes,
        order,
        1.0,
        &crate::db::writers::now_iso(),
    )
}

#[cfg(test)]
#[path = "session_plan_command_tests.rs"]
mod session_plan_command_tests;
