//! `get_pr_detail` (U9, part 1): one read-only command returning a PR's
//! summary (the `pull_request` row with its repo, labels and participants)
//! and its stored detail (`db::detail::load_detail`: reviews, threads,
//! comments, check runs, events). Reads SQLite only, on the read pool;
//! never starts gh. Failures cross IPC as typed codes only, never the id.
//! Files changed are not part of this command.

use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use crate::db::detail::{self, CheckRunRow, CommentRow, EventRow, ReviewRow, ThreadRow};
use crate::db::pr_files::{PrFileRow, load_pr_files};
use crate::db::{Db, DbError, talk};

/// Why `get_pr_detail` failed. Codes only: never the requested id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum DetailError {
    /// No stored PR has this id.
    NotFound,
    /// Reading the local database failed.
    Database,
}

/// One person or team involved in the PR, and how.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct Participant {
    pub login: String,
    /// AUTHOR, ASSIGNEE, REVIEW_REQUESTED, REVIEWER or MENTIONED.
    pub role: String,
    pub is_team: bool,
}

/// The PR's own stored fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct PrSummary {
    pub node_id: String,
    /// The PR's repo, "org/name".
    pub repo_full_name: String,
    pub number: u32,
    pub title: String,
    /// Markdown; `None` until the PR's detail was read.
    pub body: Option<String>,
    pub url: String,
    pub author_login: Option<String>,
    /// OPEN, CLOSED or MERGED.
    pub state: String,
    pub is_draft: bool,
    pub head_ref: Option<String>,
    pub head_sha: Option<String>,
    pub base_ref: Option<String>,
    /// The head branch is in a fork, so no other PR builds on it.
    pub is_fork: bool,
    /// I opened it.
    pub own: bool,
    /// Comments an assistant staged that I have not checked (U82).
    pub staged: u32,
    pub review_decision: Option<String>,
    pub mergeable: Option<String>,
    pub ci_state: Option<String>,
    pub created_at: String,
    pub remote_updated_at: String,
    /// Label names, sorted.
    pub labels: Vec<String>,
    /// Sorted by role, then login.
    pub participants: Vec<Participant>,
}

/// One review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct Review {
    pub id: String,
    pub author_login: Option<String>,
    pub state: String,
    pub commit_sha: Option<String>,
    pub submitted_at: Option<String>,
}

/// What someone wrote about the PR as a whole (U78): a review's summary or a
/// general comment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct Said {
    pub id: String,
    pub author_login: Option<String>,
    /// Markdown.
    pub body: String,
    /// `body` is only the start, in plain text, until the next sync.
    pub cut: bool,
    pub at: String,
    /// The review's state; `None` for a comment.
    pub review: Option<String>,
    pub url: Option<String>,
    /// By someone else, and new to me (U81).
    pub fresh: bool,
}

/// The conversation about a PR, oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Type)]
pub struct Talk {
    pub said: Vec<Said>,
    /// There are older comments that were not read.
    pub more: bool,
}

/// One comment; `body` is the stored preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct Comment {
    pub id: String,
    pub author_login: Option<String>,
    pub body: Option<String>,
    pub url: Option<String>,
    pub created_at: String,
}

/// One review thread with its comments, oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct Thread {
    pub id: String,
    pub path: Option<String>,
    pub line: Option<u32>,
    pub is_resolved: bool,
    pub is_outdated: bool,
    /// How many of its comments are by others and new to me (U81).
    pub fresh: u32,
    pub comments: Vec<Comment>,
}

/// One check run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct CheckRun {
    pub id: String,
    pub head_sha: String,
    pub name: String,
    pub status: Option<String>,
    pub conclusion: Option<String>,
    pub is_required: Option<bool>,
    pub details_url: Option<String>,
    pub completed_at: Option<String>,
}

/// One timeline event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct Event {
    pub id: String,
    pub kind: String,
    pub actor_login: Option<String>,
    pub actor_is_bot: bool,
    pub occurred_at: String,
    pub head_sha: Option<String>,
    pub payload: Option<String>,
}

/// A PR's summary and stored detail (output only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct PrDetailView {
    pub summary: PrSummary,
    pub reviews: Vec<Review>,
    pub threads: Vec<Thread>,
    /// How many threads there are on GitHub (`None` when unknown).
    pub threads_total: Option<u32>,
    pub talk: Talk,
    /// PR-level comments (not in a thread).
    pub comments: Vec<Comment>,
    pub check_runs: Vec<CheckRun>,
    pub events: Vec<Event>,
    /// The PR's stored changed files, ordered by path (empty when none).
    pub files: Vec<PrFile>,
    /// How many files GitHub says the PR changes (`None` when unknown).
    pub files_total: Option<u32>,
    /// True when GitHub reports more changed files than are stored, so the
    /// list is a prefix; false when the total is unknown.
    pub files_truncated: bool,
    /// Every reason the inbox engine matched for you, highest priority first
    /// (the first is the row's chip); empty when the PR was never derived.
    pub reasons: Vec<String>,
}

/// One changed file of a PR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct PrFile {
    pub path: String,
    pub additions: u32,
    pub deletions: u32,
    /// added, modified, removed, renamed, copied or changed.
    pub status: String,
}

impl From<PrFileRow> for PrFile {
    fn from(f: PrFileRow) -> Self {
        Self {
            path: f.path,
            additions: f.additions,
            deletions: f.deletions,
            status: f.status,
        }
    }
}

/// Whether `total` reports more files than the `stored` count.
pub fn files_truncated(total: Option<u32>, stored: usize) -> bool {
    total.is_some_and(|t| usize::try_from(t).unwrap_or(usize::MAX) > stored)
}

fn small<T: TryFrom<i64>>(n: i64) -> Result<T, DetailError> {
    T::try_from(n).map_err(|_| DetailError::Database)
}

impl From<ReviewRow> for Review {
    fn from(r: ReviewRow) -> Self {
        Self {
            id: r.id,
            author_login: r.author_login,
            state: r.state,
            commit_sha: r.commit_sha,
            submitted_at: r.submitted_at,
        }
    }
}

impl From<talk::Stored> for Talk {
    fn from(t: talk::Stored) -> Self {
        Self {
            more: t.more,
            said: t
                .said
                .into_iter()
                .map(|s| Said {
                    id: s.id,
                    author_login: s.author,
                    body: s.body,
                    cut: s.cut,
                    at: s.at,
                    review: s.review,
                    url: s.url,
                    fresh: s.fresh,
                })
                .collect(),
        }
    }
}

impl From<CommentRow> for Comment {
    fn from(c: CommentRow) -> Self {
        Self {
            id: c.id,
            author_login: c.author_login,
            body: c.body,
            url: c.url,
            created_at: c.created_at,
        }
    }
}

impl TryFrom<ThreadRow> for Thread {
    type Error = DetailError;
    fn try_from(t: ThreadRow) -> Result<Self, DetailError> {
        Ok(Self {
            id: t.id,
            path: t.path,
            line: t.line.map(small).transpose()?,
            is_resolved: t.is_resolved,
            is_outdated: t.is_outdated,
            fresh: 0,
            comments: t.comments.into_iter().map(Comment::from).collect(),
        })
    }
}

impl From<CheckRunRow> for CheckRun {
    fn from(c: CheckRunRow) -> Self {
        Self {
            id: c.id,
            head_sha: c.head_sha,
            name: c.name,
            status: c.status,
            conclusion: c.conclusion,
            is_required: c.is_required,
            details_url: c.details_url,
            completed_at: c.completed_at,
        }
    }
}

impl From<EventRow> for Event {
    fn from(e: EventRow) -> Self {
        Self {
            id: e.id,
            kind: e.kind,
            actor_login: e.actor_login,
            actor_is_bot: e.actor_is_bot,
            occurred_at: e.occurred_at,
            head_sha: e.head_sha,
            payload: e.payload,
        }
    }
}

/// The summary columns read for one PR, before the number is narrowed.
type SummaryRow = (PrSummary, i64);

fn summary(c: &Connection, pr_id: &str) -> Result<Option<SummaryRow>, DbError> {
    let row = c
        .query_row(
            "SELECT pr.node_id, r.full_name, pr.number, pr.title, pr.body, pr.url,
                    pr.author_login, pr.state, pr.is_draft, pr.head_ref, pr.head_sha,
                    pr.base_ref, pr.review_decision, pr.mergeable, pr.ci_state,
                    pr.created_at, pr.remote_updated_at, pr.is_fork,
                    coalesce(lower(pr.author_login) =
                      (SELECT lower(login) FROM v_pr_me WHERE pr_id = pr.node_id), 0),
                    (SELECT count(*) FROM review_draft
                      WHERE pr_id = pr.node_id AND staged_by IS NOT NULL)
             FROM pull_request pr JOIN repo r ON r.id = pr.repo_id
             WHERE pr.node_id = ?1",
            [pr_id],
            |r| {
                Ok((
                    PrSummary {
                        node_id: r.get(0)?,
                        repo_full_name: r.get(1)?,
                        number: 0,
                        title: r.get(3)?,
                        body: r.get(4)?,
                        url: r.get(5)?,
                        author_login: r.get(6)?,
                        state: r.get(7)?,
                        is_draft: r.get(8)?,
                        head_ref: r.get(9)?,
                        head_sha: r.get(10)?,
                        base_ref: r.get(11)?,
                        is_fork: r.get(17)?,
                        own: r.get(18)?,
                        staged: r.get(19)?,
                        review_decision: r.get(12)?,
                        mergeable: r.get(13)?,
                        ci_state: r.get(14)?,
                        created_at: r.get(15)?,
                        remote_updated_at: r.get(16)?,
                        labels: Vec::new(),
                        participants: Vec::new(),
                    },
                    r.get(2)?,
                ))
            },
        )
        .optional()?;
    let Some((mut s, number)) = row else {
        return Ok(None);
    };
    s.labels = c
        .prepare(
            "SELECT l.name FROM pr_label pl JOIN label l ON l.id = pl.label_id
             WHERE pl.pr_id = ?1 ORDER BY l.name",
        )?
        .query_map([pr_id], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    s.participants = c
        .prepare(
            "SELECT login, role, is_team FROM pr_participant
             WHERE pr_id = ?1 ORDER BY role, login",
        )?
        .query_map([pr_id], |r| {
            Ok(Participant {
                login: r.get(0)?,
                role: r.get(1)?,
                is_team: r.get(2)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(Some((s, number)))
}

/// The reason codes the engine stored for `pr_id` (`pr_derived.reasons_json`);
/// empty when it has none or the stored text is not a list of strings.
fn load_reasons(c: &rusqlite::Connection, pr_id: &str) -> crate::db::DbResult<Vec<String>> {
    let json: Option<String> = c
        .query_row(
            "SELECT reasons_json FROM pr_derived WHERE pr_id = ?1",
            [pr_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(json
        .and_then(|j| serde_json::from_str(&j).ok())
        .unwrap_or_default())
}

/// The summary and stored detail of `pr_id`, from SQLite only.
pub fn get_pr_detail_with(db: &Db, pr_id: &str) -> Result<PrDetailView, DetailError> {
    let read = db
        .read(|c| {
            let Some(s) = summary(c, pr_id)? else {
                return Ok(None);
            };
            let Some(d) = detail::load_detail(c, pr_id)? else {
                return Ok(None);
            };
            let total: Option<i64> = c.query_row(
                "SELECT changed_files FROM pull_request WHERE node_id = ?1",
                [pr_id],
                |r| r.get(0),
            )?;
            Ok(Some((
                s,
                d,
                load_pr_files(c, pr_id)?,
                total,
                load_reasons(c, pr_id)?,
                talk::load(c, pr_id)?,
                talk::fresh_in_threads(c, pr_id)?,
            )))
        })
        .map_err(|_| DetailError::Database)?;
    let Some(((mut summary, number), d, files, total, reasons, talk, fresh)) = read else {
        return Err(DetailError::NotFound);
    };
    summary.number = small(number)?;
    let files_total = total.map(small).transpose()?;
    Ok(PrDetailView {
        threads_total: talk.threads_total,
        talk: Talk::from(talk),
        reasons,
        files_truncated: files_truncated(files_total, files.len()),
        files_total,
        files: files.into_iter().map(PrFile::from).collect(),
        summary,
        reviews: d.reviews.into_iter().map(Review::from).collect(),
        threads: d
            .threads
            .into_iter()
            .map(|t| {
                let fresh = fresh.get(&t.id).copied().unwrap_or(0);
                Thread::try_from(t).map(|t| Thread { fresh, ..t })
            })
            .collect::<Result<_, _>>()?,
        comments: d.comments.into_iter().map(Comment::from).collect(),
        check_runs: d.check_runs.into_iter().map(CheckRun::from).collect(),
        events: d.events.into_iter().map(Event::from).collect(),
    })
}

/// A PR's summary and stored detail (database only; never starts gh).
#[tauri::command]
#[specta::specta]
pub fn get_pr_detail(db: State<'_, Arc<Db>>, pr_id: String) -> Result<PrDetailView, DetailError> {
    get_pr_detail_with(&db, &pr_id)
}

#[cfg(test)]
#[path = "detail_tests.rs"]
mod detail_tests;

#[cfg(test)]
#[path = "detail_files_tests.rs"]
mod detail_files_tests;
