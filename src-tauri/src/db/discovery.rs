//! Discovery upserts (S7, D1): repos, PRs, participants and labels.
//!
//! Every write here targets remote tables only. `pr_local_state` is never
//! read or written, and no statement deletes a `pull_request` row (so its
//! children and local state are never cascaded or replaced). Plain row
//! types; no gh types.

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use std::collections::HashSet;

use super::writers::now_iso;
use super::{Db, DbError, DbResult};

#[cfg(test)]
mod discovery_tests;
#[cfg(test)]
#[path = "login_tests.rs"]
mod login_tests;

/// One repository seen by discovery, in the org being synced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoRow {
    pub node_id: String,
    pub name: String,
    pub full_name: String,
    pub default_branch: Option<String>,
    pub is_archived: bool,
}

/// Roles discovery reports for a user. Reviews and mentions come from
/// detail sync and are left alone here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserRole {
    Author,
    Assignee,
    ReviewRequested,
}

impl UserRole {
    fn as_str(self) -> &'static str {
        match self {
            Self::Author => "AUTHOR",
            Self::Assignee => "ASSIGNEE",
            Self::ReviewRequested => "REVIEW_REQUESTED",
        }
    }
}

/// A participant on a PR. Team review requests are their own variant and
/// are stored with `is_team = 1` and login `org/slug`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParticipantRow {
    User { login: String, role: UserRole },
    TeamReviewRequest { org: String, slug: String },
}

/// A label on a PR (labels belong to the PR's repo).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelRow {
    pub name: String,
    pub color: Option<String>,
}

/// List-level PR data from discovery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrRow {
    pub node_id: String,
    pub repo_node_id: String,
    pub number: i64,
    pub title: String,
    pub body: Option<String>,
    pub url: String,
    pub author_login: Option<String>,
    /// `OPEN`, `CLOSED` or `MERGED`; anything else is refused by the schema.
    pub state: String,
    pub is_draft: bool,
    pub head_ref: Option<String>,
    pub head_sha: Option<String>,
    pub base_ref: Option<String>,
    pub review_decision: Option<String>,
    pub mergeable: Option<String>,
    pub merge_state_status: Option<String>,
    pub ci_state: Option<String>,
    pub additions: Option<i64>,
    pub deletions: Option<i64>,
    pub changed_files: Option<i64>,
    pub created_at: String,
    pub remote_updated_at: String,
    pub closed_at: Option<String>,
    pub merged_at: Option<String>,
    pub participants: Vec<ParticipantRow>,
    pub labels: Vec<LabelRow>,
}

/// Everything one org's discovery pass returned.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DiscoveryBatch {
    pub repos: Vec<RepoRow>,
    pub prs: Vec<PrRow>,
}

/// Roles this writer owns; their rows are replaced per PR on each upsert.
const OWNED_ROLES: &str = "('AUTHOR','ASSIGNEE','REVIEW_REQUESTED')";

fn invalid(login: &str, why: &'static str) -> DbError {
    DbError::InvalidParticipant {
        login: login.to_string(),
        why,
    }
}

/// Longest GitHub user or org login.
const MAX_LOGIN_LEN: usize = 39;
/// Longest team slug we accept.
const MAX_SLUG_LEN: usize = 100;
/// Suffix GitHub gives app (bot) accounts, e.g. `dependabot[bot]`.
const BOT_SUFFIX: &str = "[bot]";

/// Allow-list of the GitHub login alphabet: ASCII letters and digits,
/// joined by single hyphens, not starting or ending with one, at most
/// 39 characters. Anything outside it (control characters, NUL,
/// whitespace, '/', non-ASCII, ...) is refused because it is not listed.
pub(crate) fn is_github_login(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_LOGIN_LEN
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && !s.starts_with('-')
        && !s.ends_with('-')
        && !s.contains("--")
}

/// An account (user) login: a GitHub login, or an Enterprise Managed User
/// login `handle_shortcode` (D8): a GitHub-login handle, exactly one '_',
/// and a non-empty ASCII alphanumeric shortcode, at most 39 characters in
/// all. Org names stay on the strict [`is_github_login`].
pub(crate) fn is_account_login(s: &str) -> bool {
    if s.len() > MAX_LOGIN_LEN {
        return false;
    }
    match s.split_once('_') {
        None => is_github_login(s),
        Some((handle, code)) => {
            is_github_login(handle)
                && !code.is_empty()
                && code.bytes().all(|b| b.is_ascii_alphanumeric())
        }
    }
}

/// A user login: an account login, or one followed by the `[bot]` suffix.
pub(crate) fn is_user_login(s: &str) -> bool {
    is_account_login(s.strip_suffix(BOT_SUFFIX).unwrap_or(s))
}

/// Allow-list for team slugs: ASCII letters, digits, '-' and '_',
/// starting with a letter or digit.
fn is_team_slug(s: &str) -> bool {
    s.len() <= MAX_SLUG_LEN
        && s.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Validates a participant against the login allow-list and returns its
/// stored `(login, role, is_team)`. GitHub logins and slugs are
/// case-insensitive, so the stored login is folded to ASCII lower case:
/// `Bob` and `bob` are one participant (the schema's NOCASE key backs
/// this up for any other writer).
fn participant_key(p: &ParticipantRow) -> DbResult<(String, &'static str, bool)> {
    match p {
        ParticipantRow::User { login, role } => {
            if !is_user_login(login) {
                return Err(invalid(login, "not a GitHub login"));
            }
            Ok((login.to_ascii_lowercase(), role.as_str(), false))
        }
        ParticipantRow::TeamReviewRequest { org, slug } => {
            let login = format!("{org}/{slug}");
            if !is_github_login(org) {
                return Err(invalid(&login, "team org is not a GitHub login"));
            }
            if !is_team_slug(slug) {
                return Err(invalid(&login, "not a GitHub team slug"));
            }
            Ok((login.to_ascii_lowercase(), "REVIEW_REQUESTED", true))
        }
    }
}

/// Whether the participant tables accept `p`.
pub fn participant_ok(p: &ParticipantRow) -> bool {
    participant_key(p).is_ok()
}

/// Updates the repo by node id, else adopts a same-name row in the org,
/// else inserts it. User fields (`is_ignored`, `local_path`) are kept.
fn upsert_repo(tx: &Transaction, org_id: i64, r: &RepoRow, seen_at: &str) -> DbResult<i64> {
    let by_node: Option<i64> = tx
        .query_row(
            "SELECT id FROM repo WHERE node_id = ?1",
            [&r.node_id],
            |row| row.get(0),
        )
        .optional()?;
    let by_name: Option<i64> = tx
        .query_row(
            "SELECT id FROM repo WHERE org_id = ?1 AND name = ?2",
            params![org_id, r.name],
            |row| row.get(0),
        )
        .optional()?;
    if let (Some(a), Some(b)) = (by_node, by_name)
        && a != b
    {
        // The name moved to this node id; free it from the stale row.
        tx.execute(
            "UPDATE repo SET name = name || '#stale-' || id WHERE id = ?1",
            [b],
        )?;
    }
    let existing = by_node.or(by_name);
    let id = if let Some(id) = existing {
        tx.execute(
            "UPDATE repo SET node_id = ?2, org_id = ?3, name = ?4, full_name = ?5,
                 default_branch = COALESCE(?6, default_branch), is_archived = ?7, last_seen_at = ?8
             WHERE id = ?1",
            params![
                id,
                r.node_id,
                org_id,
                r.name,
                r.full_name,
                r.default_branch,
                r.is_archived,
                seen_at
            ],
        )?;
        id
    } else {
        tx.execute(
            "INSERT INTO repo (node_id, org_id, name, full_name, default_branch, is_archived,
                 last_seen_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                r.node_id,
                org_id,
                r.name,
                r.full_name,
                r.default_branch,
                r.is_archived,
                seen_at
            ],
        )?;
        tx.last_insert_rowid()
    };
    Ok(id)
}

fn repo_id_for(tx: &Transaction, pr: &PrRow) -> DbResult<i64> {
    tx.query_row(
        "SELECT id FROM repo WHERE node_id = ?1",
        [&pr.repo_node_id],
        |row| row.get(0),
    )
    .optional()?
    .ok_or_else(|| DbError::UnknownRepo {
        pr: pr.node_id.clone(),
        repo: pr.repo_node_id.clone(),
    })
}

/// Inserts or updates the PR row in place (never REPLACE, which would
/// delete it and cascade its children). `detail_fetched_at` is kept.
fn upsert_pr(tx: &Transaction, repo_id: i64, p: &PrRow, fetched_at: &str) -> DbResult<()> {
    tx.execute(
        "INSERT INTO pull_request (node_id, repo_id, number, title, body, url, author_login,
             state, is_draft, head_ref, head_sha, base_ref, review_decision, mergeable,
             merge_state_status, ci_state, additions, deletions, changed_files, created_at,
             remote_updated_at, closed_at, merged_at, summary_fetched_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
             ?18, ?19, ?20, ?21, ?22, ?23, ?24)
         ON CONFLICT(node_id) DO UPDATE SET
             repo_id = excluded.repo_id, number = excluded.number, title = excluded.title,
             body = COALESCE(excluded.body, pull_request.body), url = excluded.url, author_login = excluded.author_login,
             state = excluded.state, is_draft = excluded.is_draft,
             head_ref = excluded.head_ref, head_sha = excluded.head_sha,
             base_ref = excluded.base_ref, review_decision = excluded.review_decision,
             mergeable = CASE WHEN excluded.mergeable IS NULL
                     AND excluded.head_sha IS pull_request.head_sha
                 THEN pull_request.mergeable ELSE excluded.mergeable END,
             merge_state_status = CASE WHEN excluded.merge_state_status IS NULL
                     AND excluded.head_sha IS pull_request.head_sha
                 THEN pull_request.merge_state_status ELSE excluded.merge_state_status END,
             ci_state = excluded.ci_state, additions = excluded.additions,
             deletions = excluded.deletions, changed_files = COALESCE(excluded.changed_files, pull_request.changed_files),
             created_at = excluded.created_at, remote_updated_at = excluded.remote_updated_at,
             closed_at = excluded.closed_at, merged_at = excluded.merged_at,
             summary_fetched_at = excluded.summary_fetched_at",
        params![
            p.node_id,
            repo_id,
            p.number,
            p.title,
            p.body,
            p.url,
            p.author_login,
            p.state,
            p.is_draft,
            p.head_ref,
            p.head_sha,
            p.base_ref,
            p.review_decision,
            p.mergeable,
            p.merge_state_status,
            p.ci_state,
            p.additions,
            p.deletions,
            p.changed_files,
            p.created_at,
            p.remote_updated_at,
            p.closed_at,
            p.merged_at,
            fetched_at
        ],
    )?;
    Ok(())
}

/// Replaces the discovery-owned participant rows of one PR.
fn replace_participants(tx: &Transaction, p: &PrRow) -> DbResult<()> {
    let keys = p
        .participants
        .iter()
        .map(participant_key)
        .collect::<DbResult<Vec<_>>>()?;
    tx.execute(
        &format!("DELETE FROM pr_participant WHERE pr_id = ?1 AND role IN {OWNED_ROLES}"),
        [&p.node_id],
    )?;
    let mut stmt = tx.prepare(
        "INSERT INTO pr_participant (pr_id, login, role, is_team) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(pr_id, login, role) DO NOTHING",
    )?;
    for (login, role, is_team) in keys {
        stmt.execute(params![p.node_id, login, role, is_team])?;
    }
    Ok(())
}

/// Upserts the PR's labels into its repo and replaces its label links.
fn replace_labels(tx: &Transaction, repo_id: i64, p: &PrRow) -> DbResult<()> {
    tx.execute("DELETE FROM pr_label WHERE pr_id = ?1", [&p.node_id])?;
    let mut upsert = tx.prepare(
        "INSERT INTO label (repo_id, name, color) VALUES (?1, ?2, ?3)
         ON CONFLICT(repo_id, name) DO UPDATE SET color = excluded.color
         RETURNING id",
    )?;
    let mut link = tx.prepare(
        "INSERT INTO pr_label (pr_id, label_id) VALUES (?1, ?2)
         ON CONFLICT(pr_id, label_id) DO NOTHING",
    )?;
    for l in &p.labels {
        let id: i64 = upsert.query_row(params![repo_id, l.name, l.color], |r| r.get(0))?;
        link.execute(params![p.node_id, id])?;
    }
    Ok(())
}

/// Writes one org's discovery batch in a single transaction: any error
/// rolls the whole batch back. Never touches `pr_local_state`.
pub fn upsert_discovery(
    conn: &Connection,
    org_id: i64,
    batch: &DiscoveryBatch,
    fetched_at: &str,
) -> DbResult<()> {
    upsert_discovery_then(conn, org_id, batch, fetched_at, |_, _| Ok(()))
}

/// [`upsert_discovery`], then `after` in the same transaction with the ids of
/// the batch's PRs whose detail is already stored (the others are derived
/// once their detail arrives).
pub fn upsert_discovery_then(
    conn: &Connection,
    org_id: i64,
    batch: &DiscoveryBatch,
    fetched_at: &str,
    after: impl FnOnce(&Transaction, &[String]) -> DbResult<()>,
) -> DbResult<()> {
    let tx = conn.unchecked_transaction()?;
    for r in &batch.repos {
        upsert_repo(&tx, org_id, r, fetched_at)?;
    }
    for p in &batch.prs {
        let repo_id = repo_id_for(&tx, p)?;
        upsert_pr(&tx, repo_id, p, fetched_at)?;
        replace_participants(&tx, p)?;
        replace_labels(&tx, repo_id, p)?;
    }
    let mut detailed = Vec::new();
    {
        let mut has_detail = tx.prepare(
            "SELECT 1 FROM pull_request WHERE node_id = ?1 AND detail_fetched_at IS NOT NULL",
        )?;
        for p in &batch.prs {
            if has_detail.exists([&p.node_id])? {
                detailed.push(p.node_id.clone());
            }
        }
    }
    after(&tx, &detailed)?;
    tx.commit()?;
    Ok(())
}

/// Stores every repo of an org's catalog (repos with no open PR included) in
/// one transaction. PR rows and user fields (`is_ignored`, `local_path`) are
/// untouched.
pub fn upsert_repo_catalog(
    conn: &Connection,
    org_id: i64,
    repos: &[RepoRow],
    seen_at: &str,
) -> DbResult<()> {
    let tx = conn.unchecked_transaction()?;
    for r in repos {
        upsert_repo(&tx, org_id, r, seen_at)?;
    }
    tx.commit()?;
    Ok(())
}

/// Stores each repo's last push and, when the list of contributed repos could
/// be read, which of the org's repos are on it. `None` keeps the old marks.
pub fn set_repo_activity(
    conn: &Connection,
    org_id: i64,
    pushed: &[(String, Option<String>)],
    contributed: Option<&HashSet<String>>,
) -> DbResult<()> {
    let tx = conn.unchecked_transaction()?;
    for (node_id, at) in pushed {
        tx.execute(
            "UPDATE repo SET pushed_at = ?3 WHERE org_id = ?1 AND node_id = ?2",
            params![org_id, node_id, at],
        )?;
        if let Some(set) = contributed {
            tx.execute(
                "UPDATE repo SET contributed = ?3 WHERE org_id = ?1 AND node_id = ?2",
                params![org_id, node_id, set.contains(node_id)],
            )?;
        }
    }
    tx.commit()?;
    Ok(())
}

impl Db {
    /// [`set_repo_activity`] through the writer connection.
    pub fn set_repo_activity(
        &self,
        org_id: i64,
        pushed: &[(String, Option<String>)],
        contributed: Option<&HashSet<String>>,
    ) -> DbResult<()> {
        self.write(|c| set_repo_activity(c, org_id, pushed, contributed))
    }

    /// Writes an org's repo catalog through the writer connection.
    pub fn upsert_repo_catalog(&self, org_id: i64, repos: &[RepoRow]) -> DbResult<()> {
        let now = now_iso();
        self.write(|c| upsert_repo_catalog(c, org_id, repos, &now))
    }

    /// Writes a discovery batch for `org_id`, through the writer connection.
    pub fn upsert_discovery(&self, org_id: i64, batch: &DiscoveryBatch) -> DbResult<()> {
        let now = now_iso();
        self.write(|c| upsert_discovery(c, org_id, batch, &now))
    }

    /// [`upsert_discovery_then`] through the writer connection.
    pub fn upsert_discovery_then(
        &self,
        org_id: i64,
        batch: &DiscoveryBatch,
        after: impl FnOnce(&Transaction, &[String]) -> DbResult<()>,
    ) -> DbResult<()> {
        let now = now_iso();
        self.write(|c| upsert_discovery_then(c, org_id, batch, &now, after))
    }
}
