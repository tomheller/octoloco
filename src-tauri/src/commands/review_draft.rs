//! Comments in the review view (U62 to U65): written and kept here, moved
//! along when the PR changes, and sent as one review when the user submits
//! it (R5). Also the threads already on GitHub, from the last sync.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use super::review::{self, DiffChange, ReviewError, blocking};
use super::routing::{ClientSource, SystemClients, client_for_org};
use crate::db::review::{self as store, DraftRow, NewDraft, Reviewed};
use crate::db::{Db, DbError, talk};
use crate::gh::error::GhError;
use crate::gh::review_write::{self as gh, OutReply, OutReview, OutThread, SendError, Spot};
use crate::git::review::{self as git, FileChange, TextDiff};

/// A line of the old or the new version, counted from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct LineSpot {
    pub old: bool,
    pub line: u32,
}

/// A rectangle on one version of an image, in the image's own pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Area {
    pub old: bool,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub image_width: u32,
    pub image_height: u32,
}

/// What a comment is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum Anchor {
    File,
    Lines { start: LineSpot, end: LineSpot },
    Area(Area),
}

/// A comment that is not submitted yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ReviewDraft {
    pub id: u32,
    pub path: String,
    /// Where it is in the version shown.
    pub anchor: Anchor,
    pub body: String,
    /// False when the PR changed and what it was about is gone.
    pub placed: bool,
    /// The thread on GitHub it answers (U68).
    pub reply_to: Option<String>,
    /// A note for me, never sent (U70).
    pub private: bool,
    /// The assistant that staged it over MCP, until I checked it (U82). It is
    /// in no review before that.
    pub staged_by: Option<String>,
}

/// What assistants staged for a PR that is open in the review view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub enum StagedNews {
    /// The same as the view has.
    Same,
    Now(Vec<ReviewDraft>),
    /// They are about newer commits than the view shows.
    Moved,
}

/// One comment of a thread on GitHub.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ThreadNote {
    pub author: Option<String>,
    pub body: String,
    pub at: String,
    pub url: Option<String>,
    /// False when `body` may be only the start of its text.
    pub whole: bool,
    /// Its id, when it suggests a change that can be applied (U75).
    pub apply: Option<String>,
}

/// A review thread on GitHub.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ReviewThread {
    pub id: String,
    pub path: String,
    /// The file for an outdated thread: its lines are gone.
    pub anchor: Anchor,
    pub resolved: bool,
    pub outdated: bool,
    /// Ticked off in the feedback list (U75).
    pub done: bool,
    /// How many of its comments are by others and new to me (U81).
    pub fresh: u32,
    pub notes: Vec<ThreadNote>,
}

/// What a submitted review says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum ReviewVerdict {
    Comment,
    Approve,
    RequestChanges,
}

/// Why a review was not submitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum SubmitError {
    /// Nothing arrived on GitHub: no connection, or a rate limit.
    NotSent,
    GhMissing,
    /// gh is not signed in as the PR's account, or it has no access.
    NotAllowed,
    WrongAccount,
    /// There are commits the user has not seen.
    Moved,
    /// A review of mine was started on GitHub and not submitted.
    PendingThere,
    OwnPr,
    /// GitHub does not take a comment where one of them is.
    BadPlace,
    Refused,
    /// The unsubmitted review could not be removed from GitHub.
    LeftPending,
    /// It may or may not have arrived.
    Unsure,
    /// Neither a summary nor a comment.
    Empty,
    /// A waiting comment's lines are gone.
    Unplaced,
    /// Another review is on its way.
    Busy,
    /// It arrived, but the waiting comments could not be cleared.
    NotCleared,
    /// The changes or the database could not be read. Nothing was sent.
    Local,
}

impl From<SendError> for SubmitError {
    fn from(e: SendError) -> Self {
        match e {
            SendError::NotSent => Self::NotSent,
            SendError::GhMissing => Self::GhMissing,
            SendError::NotAllowed => Self::NotAllowed,
            SendError::WrongAccount => Self::WrongAccount,
            SendError::Moved => Self::Moved,
            SendError::PendingThere => Self::PendingThere,
            SendError::OwnPr => Self::OwnPr,
            SendError::BadPlace => Self::BadPlace,
            SendError::Refused => Self::Refused,
            SendError::LeftPending => Self::LeftPending,
            SendError::Unsure => Self::Unsure,
        }
    }
}

impl From<ReviewError> for SubmitError {
    fn from(_: ReviewError) -> Self {
        Self::Local
    }
}

impl From<DbError> for SubmitError {
    fn from(_: DbError) -> Self {
        Self::Local
    }
}

fn hunks_of(clone: &Path, old: Option<&str>, new: Option<&str>) -> Vec<git::Change> {
    match git::text_diff(clone, old, new, false) {
        Ok(TextDiff::Text { old, new, changes }) => git::comment_hunks(&changes, &old, &new),
        _ => Vec::new(),
    }
}

/// True when both ends are in one stretch GitHub takes comments on.
fn fits(hunks: &[git::Change], start: LineSpot, end: LineSpot) -> bool {
    let has = |h: &git::Change, s: LineSpot| {
        let (from, count) = if s.old {
            (h.old_start, h.old_count)
        } else {
            (h.new_start, h.new_count)
        };
        s.line > from && s.line <= from + count
    };
    let ordered = start.old != end.old || start.line <= end.line;
    ordered && hunks.iter().any(|h| has(h, start) && has(h, end))
}

fn area_ok(a: &Area) -> bool {
    a.width > 0
        && a.height > 0
        && a.x.checked_add(a.width).is_some_and(|r| r <= a.image_width)
        && a.y
            .checked_add(a.height)
            .is_some_and(|b| b <= a.image_height)
}

/// Whether a comment holds a change for GitHub to apply: a fenced block named
/// "suggestion".
fn suggests(body: &str) -> bool {
    body.lines().any(|l| {
        let l = l.trim();
        let name = l.trim_start_matches(['`', '~']);
        l.len() - name.len() >= 3 && name.trim().eq_ignore_ascii_case("suggestion")
    })
}

/// Where a waiting comment belongs in the PR as it is now, if anywhere.
fn place(clone: &Path, files: &[FileChange], d: &DraftRow, anchor: Anchor) -> Option<Anchor> {
    let f = files.iter().find(|f| f.path == d.path)?;
    match anchor {
        Anchor::File => Some(anchor),
        Anchor::Area(a) => {
            let same = if a.old {
                f.old_blob == d.old_blob
            } else {
                f.new_blob == d.new_blob
            };
            same.then_some(anchor)
        }
        Anchor::Lines { start, end } => {
            if f.old_blob == d.old_blob && f.new_blob == d.new_blob {
                return Some(anchor);
            }
            let changes = |old: bool| {
                let (was, is) = if old {
                    (&d.old_blob, &f.old_blob)
                } else {
                    (&d.new_blob, &f.new_blob)
                };
                if was == is {
                    return Some(Vec::new());
                }
                match git::text_diff(clone, was.as_deref(), is.as_deref(), false) {
                    Ok(TextDiff::Text { changes, .. }) => Some(changes),
                    _ => None,
                }
            };
            let first = changes(start.old)?;
            let last = if start.old == end.old {
                first.clone()
            } else {
                changes(end.old)?
            };
            let find = |changes: &[git::Change], line: u32| {
                Some(git::moved_line(changes, line.checked_sub(1)?)? + 1)
            };
            let from = LineSpot {
                line: find(&first, start.line)?,
                ..start
            };
            let to = LineSpot {
                line: find(&last, end.line)?,
                ..end
            };
            // A suggestion replaces every line in between, so it must not
            // undo what was changed there since (U66).
            if !start.old && !end.old && suggests(&d.body) {
                let whole = (start.line..=end.line)
                    .all(|l| find(&first, l) == Some(from.line + (l - start.line)));
                if !whole {
                    return None;
                }
            }
            let (start, end) = (from, to);
            let hunks = hunks_of(clone, f.old_blob.as_deref(), f.new_blob.as_deref());
            fits(&hunks, start, end).then_some(Anchor::Lines { start, end })
        }
    }
}

/// How an area is told to people who read the comment on GitHub.
fn area_line(a: &Area) -> String {
    format!(
        "**Marked area of the {} version:** {} × {} px at {}, {} (image {} × {} px)",
        if a.old { "old" } else { "new" },
        a.width,
        a.height,
        a.x,
        a.y,
        a.image_width,
        a.image_height
    )
}

/// Reads [`area_line`] back from a comment's text, plain or Markdown: the
/// area, and the text after it.
pub(super) fn read_area(body: &str) -> Option<(Area, &str)> {
    let (rest, end) = match body.strip_prefix("**") {
        Some(rest) => (rest, " version:** "),
        None => (body, " version: "),
    };
    let rest = rest.strip_prefix("Marked area of the ")?;
    let (side, rest) = rest.split_once(end)?;
    let (inside, after) = rest.split_once(" px)")?;
    let mut n = inside
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .map(str::parse::<u32>);
    let mut next = || n.next()?.ok();
    let a = Area {
        old: match side {
            "old" => true,
            "new" => false,
            _ => return None,
        },
        width: next()?,
        height: next()?,
        x: next()?,
        y: next()?,
        image_width: next()?,
        image_height: next()?,
    };
    area_ok(&a).then(|| (a, after.trim_start()))
}

pub(crate) fn threads(c: &rusqlite::Connection, pr_id: &str) -> Result<Vec<ReviewThread>, DbError> {
    let mut st = c.prepare(
        "SELECT id, path, line, on_old_side, start_line, start_on_old_side, is_resolved, is_outdated
           FROM review_thread WHERE pr_id = ?1 AND path IS NOT NULL ORDER BY id",
    )?;
    let rows = st.query_map([pr_id], |r| {
        let end = r.get::<_, Option<u32>>(2)?.map(|line| (r.get(3), line));
        let end = match end {
            Some((old, line)) => Some(LineSpot { old: old?, line }),
            None => None,
        };
        let start = match r.get::<_, Option<u32>>(4)? {
            Some(line) => Some(LineSpot {
                old: r.get(5)?,
                line,
            }),
            None => end,
        };
        let outdated: bool = r.get(7)?;
        Ok(ReviewThread {
            id: r.get(0)?,
            path: r.get(1)?,
            anchor: match (start, end) {
                (Some(start), Some(end)) if !outdated => Anchor::Lines { start, end },
                _ => Anchor::File,
            },
            resolved: r.get(6)?,
            outdated,
            done: false,
            fresh: 0,
            notes: Vec::new(),
        })
    })?;
    let mut out = rows.collect::<Result<Vec<_>, _>>()?;
    let done = store::done_threads(c, pr_id)?;
    let fresh = talk::fresh_in_threads(c, pr_id)?;
    for t in &mut out {
        t.fresh = fresh.get(&t.id).copied().unwrap_or(0);
        t.done = done.contains(&t.id);
    }
    let mut st = c.prepare(
        "SELECT author_login, coalesce(body_preview, ''), created_at, url FROM comment
          WHERE thread_id = ?1 ORDER BY created_at, id",
    )?;
    for t in &mut out {
        t.notes = st
            .query_map([&t.id], |r| {
                Ok(ThreadNote {
                    author: r.get(0)?,
                    body: r.get(1)?,
                    at: r.get(2)?,
                    url: r.get(3)?,
                    whole: false,
                    apply: None,
                })
            })?
            .collect::<Result<_, _>>()?;
        if let Some(first) = t.notes.first_mut()
            && let Some((area, text)) = read_area(&first.body)
        {
            let text = text.to_string();
            first.body = text;
            if !t.outdated {
                t.anchor = Anchor::Area(area);
            }
        }
    }
    out.retain(|t| !t.notes.is_empty());
    Ok(out)
}

pub(crate) fn waiting(
    db: &Db,
    pr_id: &str,
    clone: &Path,
    files: &[FileChange],
) -> Result<Vec<ReviewDraft>, ReviewError> {
    let (rows, open) = db.read(|c| {
        let rows = store::drafts(c, pr_id)?;
        let mut there = HashSet::new();
        for t in rows.iter().filter_map(|d| d.thread_id.as_ref()) {
            if store::has_thread(c, pr_id, t)? {
                there.insert(t.clone());
            }
        }
        Ok((rows, there))
    })?;
    rows.into_iter()
        .map(|d| {
            let anchor: Anchor =
                serde_json::from_str(&d.anchor).map_err(|_| ReviewError::Database)?;
            let now = match &d.thread_id {
                Some(t) => open.contains(t).then_some(anchor),
                None => place(clone, files, &d, anchor),
            };
            Ok(ReviewDraft {
                anchor: now.unwrap_or(anchor),
                placed: now.is_some(),
                id: d.id,
                path: d.path,
                body: d.body,
                reply_to: d.thread_id,
                private: d.private,
                staged_by: d.staged_by,
            })
        })
        .collect()
}

fn is_own(db: &Db, pr_id: &str) -> Result<bool, DbError> {
    db.read(|c| {
        Ok(c.query_row(
            "SELECT coalesce(lower(p.author_login) = lower(m.login), 0)
               FROM pull_request p LEFT JOIN v_pr_me m ON m.pr_id = p.node_id
              WHERE p.node_id = ?1",
            [pr_id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(false))
    })
}

type Loaded = (bool, Vec<ReviewDraft>, String, Vec<ReviewThread>);

/// What `open_review` shows besides the changes.
pub(super) fn load(
    db: &Db,
    pr_id: &str,
    clone: &Path,
    files: &[FileChange],
) -> Result<Loaded, ReviewError> {
    let (summary, threads) = db.read(|c| Ok((store::summary(c, pr_id)?, threads(c, pr_id)?)))?;
    Ok((
        is_own(db, pr_id)?,
        waiting(db, pr_id, clone, files)?,
        summary,
        threads,
    ))
}

/// A comment as the view sends it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Type)]
pub struct DraftInput {
    pub path: String,
    /// The file's two versions in the whole PR.
    pub old_blob: Option<String>,
    pub new_blob: Option<String>,
    pub anchor: Anchor,
    pub body: String,
    /// The thread it answers; `anchor` is then the file.
    pub reply_to: Option<String>,
    pub private: bool,
}

pub fn add_draft_with(db: &Db, pr_id: &str, d: &DraftInput) -> Result<ReviewDraft, ReviewError> {
    keep_draft(db, pr_id, d, None)
}

/// Stores a comment; with `staged_by` it is one the user has yet to check.
pub(crate) fn keep_draft(
    db: &Db,
    pr_id: &str,
    d: &DraftInput,
    staged_by: Option<&str>,
) -> Result<ReviewDraft, ReviewError> {
    let pr = review::load(db, pr_id)?;
    if let Some(t) = &d.reply_to
        && (d.anchor != Anchor::File || !db.read(|c| store::has_thread(c, pr_id, t))?)
    {
        return Err(ReviewError::Invalid);
    }
    let good = match &d.anchor {
        Anchor::File => true,
        Anchor::Area(a) => area_ok(a),
        Anchor::Lines { start, end } => {
            let hunks = hunks_of(&pr.clone, d.old_blob.as_deref(), d.new_blob.as_deref());
            fits(&hunks, *start, *end)
        }
    };
    if !good {
        return Err(ReviewError::Invalid);
    }
    let anchor = serde_json::to_string(&d.anchor).map_err(|_| ReviewError::Invalid)?;
    let new = NewDraft {
        path: &d.path,
        old_blob: d.old_blob.as_deref(),
        new_blob: d.new_blob.as_deref(),
        anchor: &anchor,
        body: d.body.trim_end(),
        thread_id: d.reply_to.as_deref(),
        private: d.private,
        staged_by,
    };
    let now = crate::db::writers::now_iso();
    let id = db.write(|c| store::add_draft(c, pr_id, &new, &now))?;
    Ok(ReviewDraft {
        id,
        path: d.path.clone(),
        anchor: d.anchor,
        body: new.body.into(),
        placed: true,
        reply_to: d.reply_to.clone(),
        private: d.private,
        staged_by: staged_by.map(Into::into),
    })
}

/// What is staged now, for a view that shows `head` and has the comments
/// `known`.
pub fn staged_news_with(
    db: &Db,
    pr_id: &str,
    head: &str,
    known: &[u32],
) -> Result<StagedNews, ReviewError> {
    let now = db.read(|c| store::staged_ids(c, pr_id))?;
    if now == known {
        return Ok(StagedNews::Same);
    }
    if now.is_empty() {
        return Ok(StagedNews::Now(Vec::new()));
    }
    let pr = review::load(db, pr_id)?;
    let tips = git::local_tips(&pr.clone, pr.number).ok_or(ReviewError::Fetch)?;
    if tips.head != head {
        return Ok(StagedNews::Moved);
    }
    let (_, _, files) = review::changes(&pr.clone, &tips)?;
    let mut drafts = waiting(db, pr_id, &pr.clone, &files)?;
    drafts.retain(|d| d.staged_by.is_some());
    Ok(StagedNews::Now(drafts))
}

/// The review to send and the ids of the comments in it.
fn outgoing(
    db: &Db,
    pr_id: &str,
    head: &str,
    verdict: ReviewVerdict,
    anyway: bool,
) -> Result<(OutReview, Vec<u32>, String), SubmitError> {
    let pr = review::load(db, pr_id)?;
    let tips = git::local_tips(&pr.clone, pr.number).ok_or(SubmitError::Local)?;
    // The clone has moved on under this window: its lines are not these.
    if tips.head != head {
        return Err(SubmitError::Moved);
    }
    let (_, _, files) = review::changes(&pr.clone, &tips)?;
    let mut drafts = waiting(db, pr_id, &pr.clone, &files)?;
    // Nor what an assistant staged and I have not checked (U82).
    drafts.retain(|d| !d.private && d.staged_by.is_none());
    let summary = db.read(|c| store::summary(c, pr_id))?;
    if verdict != ReviewVerdict::Comment && is_own(db, pr_id)? {
        return Err(SubmitError::OwnPr);
    }
    if drafts.iter().any(|d| !d.placed) {
        return Err(SubmitError::Unplaced);
    }
    if verdict != ReviewVerdict::Approve && drafts.is_empty() && summary.trim().is_empty() {
        return Err(SubmitError::Empty);
    }
    let ids = drafts.iter().map(|d| d.id).collect();
    let spot = |s: LineSpot| Spot {
        old: s.old,
        line: s.line,
    };
    let (answers, comments): (Vec<_>, Vec<_>) =
        drafts.into_iter().partition(|d| d.reply_to.is_some());
    let replies = answers
        .into_iter()
        .filter_map(|d| {
            Some(OutReply {
                thread_id: d.reply_to?,
                body: d.body,
            })
        })
        .collect();
    let threads = comments
        .into_iter()
        .map(|d| OutThread {
            path: d.path,
            lines: match d.anchor {
                Anchor::Lines { start, end } => Some((spot(start), spot(end))),
                Anchor::File | Anchor::Area(_) => None,
            },
            body: match &d.anchor {
                Anchor::Area(a) => format!("{}\n\n{}", area_line(a), d.body),
                _ => d.body,
            },
        })
        .collect();
    let out = OutReview {
        pr_id: pr_id.into(),
        head: head.into(),
        event: match verdict {
            ReviewVerdict::Comment => gh::Event::Comment,
            ReviewVerdict::Approve => gh::Event::Approve,
            ReviewVerdict::RequestChanges => gh::Event::RequestChanges,
        },
        body: summary.trim().into(),
        threads,
        replies,
        anyway,
    };
    Ok((out, ids, summary))
}

/// One at a time: a second click must not send anything twice.
static SENDING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// gh as the account that owns the PR, and its login.
pub(super) async fn client_for_pr<S: ClientSource>(
    src: &S,
    db: &Arc<Db>,
    pr_id: &str,
) -> Result<(S::Client, String), SubmitError> {
    let org: i64 = db
        .read(|c| {
            Ok(c.query_row(
                "SELECT r.org_id FROM pull_request p JOIN repo r ON r.id = p.repo_id
                  WHERE p.node_id = ?1",
                [pr_id],
                |r| r.get(0),
            )?)
        })
        .map_err(|_| SubmitError::Local)?;
    client_for_org(src, db, org)
        .await
        .map_err(|e| match e {
            GhError::GhMissing => SubmitError::GhMissing,
            _ => SubmitError::NotAllowed,
        })?
        .ok_or(SubmitError::NotAllowed)
}

fn known_thread(db: &Db, pr_id: &str, thread_id: &str) -> Result<(), SubmitError> {
    if db.read(|c| store::has_thread(c, pr_id, thread_id))? {
        Ok(())
    } else {
        Err(SubmitError::Local)
    }
}

/// Answers a thread on GitHub at once (U68).
pub async fn send_reply_with<S: ClientSource>(
    src: &S,
    db: &Arc<Db>,
    pr_id: &str,
    thread_id: &str,
    body: &str,
) -> Result<(), SubmitError> {
    let _sending = SENDING.try_lock().map_err(|_| SubmitError::Busy)?;
    store::check_comment(body).map_err(|_| SubmitError::Empty)?;
    known_thread(db, pr_id, thread_id)?;
    let (client, login) = client_for_pr(src, db, pr_id).await?;
    let out = OutReply {
        thread_id: thread_id.into(),
        body: body.trim_end().into(),
    };
    Ok(gh::reply(&client, &login, pr_id, &out).await?)
}

/// Writes a general comment on the PR at once (U80).
pub async fn send_comment_with<S: ClientSource>(
    src: &S,
    db: &Arc<Db>,
    pr_id: &str,
    body: &str,
) -> Result<(), SubmitError> {
    let _sending = SENDING.try_lock().map_err(|_| SubmitError::Busy)?;
    store::check_comment(body).map_err(|_| SubmitError::Empty)?;
    let (client, login) = client_for_pr(src, db, pr_id).await?;
    Ok(gh::comment(&client, &login, pr_id, body.trim_end()).await?)
}

/// Asks someone who reviewed my PR to look again (U80).
pub async fn ask_again_with<S: ClientSource>(
    src: &S,
    db: &Arc<Db>,
    pr_id: &str,
    who: &str,
) -> Result<(), SubmitError> {
    let _sending = SENDING.try_lock().map_err(|_| SubmitError::Busy)?;
    if !is_own(db, pr_id)? {
        return Err(SubmitError::NotAllowed);
    }
    let (client, login) = client_for_pr(src, db, pr_id).await?;
    Ok(gh::ask_again(&client, &login, pr_id, who).await?)
}

/// Resolves or reopens a thread on GitHub (U68).
pub async fn resolve_thread_with<S: ClientSource>(
    src: &S,
    db: &Arc<Db>,
    pr_id: &str,
    thread_id: &str,
    resolved: bool,
) -> Result<(), SubmitError> {
    known_thread(db, pr_id, thread_id)?;
    let (client, login) = client_for_pr(src, db, pr_id).await?;
    gh::set_resolved(&client, &login, pr_id, thread_id, resolved).await?;
    // Only a copy: the next sync says the same.
    let _ = db.write(|c| store::set_thread_resolved(c, thread_id, resolved));
    Ok(())
}

pub async fn submit_review_with<S: ClientSource>(
    src: &S,
    db: &Arc<Db>,
    pr_id: String,
    head: String,
    verdict: ReviewVerdict,
    anyway: bool,
) -> Result<(), SubmitError> {
    let _sending = SENDING.try_lock().map_err(|_| SubmitError::Busy)?;

    let (db2, id2, head2) = (Arc::clone(db), pr_id.clone(), head.clone());
    let (out, ids, summary) =
        tauri::async_runtime::spawn_blocking(move || outgoing(&db2, &id2, &head2, verdict, anyway))
            .await
            .map_err(|_| SubmitError::Local)??;

    let (client, login) = client_for_pr(src, db, &pr_id).await?;
    gh::send(&client, &login, &out).await?;

    let db = Arc::clone(db);
    tauri::async_runtime::spawn_blocking(move || {
        let mark = Reviewed {
            head,
            at: crate::db::writers::now_iso(),
        };
        db.write(|c| store::submitted(c, &pr_id, &ids, &summary, &mark))
            .map_err(|_| SubmitError::NotCleared)?;
        // Keeps the reviewed commit after a force push; the mark works without.
        if let Ok(pr) = review::load(&db, &pr_id) {
            let _ = git::keep_reviewed(&pr.clone, pr.number, &mark.head);
        }
        Ok(())
    })
    .await
    .map_err(|_| SubmitError::NotCleared)?
}

/// The stretches of a file that take comments: its changes, with the lines
/// around them that GitHub shows too.
#[tauri::command]
#[specta::specta]
pub async fn comment_hunks(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    old_blob: Option<String>,
    new_blob: Option<String>,
) -> Result<Vec<DiffChange>, ReviewError> {
    let db = Arc::clone(&db);
    blocking(move || {
        let pr = review::load(&db, &pr_id)?;
        Ok(
            hunks_of(&pr.clone, old_blob.as_deref(), new_blob.as_deref())
                .into_iter()
                .map(|c| DiffChange {
                    old_start: c.old_start,
                    old_count: c.old_count,
                    new_start: c.new_start,
                    new_count: c.new_count,
                })
                .collect(),
        )
    })
    .await
}

/// Keeps a new comment on this machine until the review is submitted.
#[tauri::command]
#[specta::specta]
pub async fn add_review_draft(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    draft: DraftInput,
) -> Result<ReviewDraft, ReviewError> {
    let db = Arc::clone(&db);
    blocking(move || add_draft_with(&db, &pr_id, &draft)).await
}

/// What assistants staged since the view last asked (U82).
#[tauri::command]
#[specta::specta]
pub async fn staged_news(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    head: String,
    known: Vec<u32>,
) -> Result<StagedNews, ReviewError> {
    let db = Arc::clone(&db);
    blocking(move || staged_news_with(&db, &pr_id, &head, &known)).await
}

/// Changes a waiting comment's text; with `on_file` it is about the whole
/// file from now on.
#[tauri::command]
#[specta::specta]
pub fn update_review_draft(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    id: u32,
    body: String,
    on_file: bool,
) -> Result<(), ReviewError> {
    let now = crate::db::writers::now_iso();
    let anchor = serde_json::to_string(&Anchor::File).map_err(|_| ReviewError::Invalid)?;
    let anchor = on_file.then_some(anchor.as_str());
    Ok(db.write(|c| store::update_draft(c, &pr_id, id, body.trim_end(), anchor, &now))?)
}

/// Makes a waiting comment a private note, or a note a comment (U70).
#[tauri::command]
#[specta::specta]
pub fn set_draft_private(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    id: u32,
    on: bool,
) -> Result<(), ReviewError> {
    Ok(db.write(|c| store::set_draft_private(c, &pr_id, id, on))?)
}

/// Answers a review thread on GitHub at once.
#[tauri::command]
#[specta::specta]
pub async fn send_reply(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    thread_id: String,
    body: String,
) -> Result<(), SubmitError> {
    let db = Arc::clone(&db);
    send_reply_with(&SystemClients, &db, &pr_id, &thread_id, &body).await
}

/// Writes a general comment on the PR at once.
#[tauri::command]
#[specta::specta]
pub async fn send_comment(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    body: String,
) -> Result<(), SubmitError> {
    let db = Arc::clone(&db);
    send_comment_with(&SystemClients, &db, &pr_id, &body).await
}

/// Asks someone who reviewed my PR to look again.
#[tauri::command]
#[specta::specta]
pub async fn ask_again(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    login: String,
) -> Result<(), SubmitError> {
    let db = Arc::clone(&db);
    ask_again_with(&SystemClients, &db, &pr_id, &login).await
}

/// Resolves a review thread on GitHub, or reopens it.
#[tauri::command]
#[specta::specta]
pub async fn resolve_thread(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    thread_id: String,
    resolved: bool,
) -> Result<(), SubmitError> {
    let db = Arc::clone(&db);
    resolve_thread_with(&SystemClients, &db, &pr_id, &thread_id, resolved).await
}

#[tauri::command]
#[specta::specta]
pub fn delete_review_draft(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    id: u32,
) -> Result<(), ReviewError> {
    Ok(db.write(|c| store::delete_draft(c, &pr_id, id))?)
}

/// Keeps the review's summary until it is submitted.
#[tauri::command]
#[specta::specta]
pub fn set_review_summary(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    body: String,
) -> Result<(), ReviewError> {
    Ok(db.write(|c| store::set_summary(c, &pr_id, &body))?)
}

/// Submits the waiting comments and the summary as one review on GitHub, for
/// the commit `head` that is on screen.
#[tauri::command]
#[specta::specta]
pub async fn submit_review(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    head: String,
    verdict: ReviewVerdict,
    anyway: bool,
) -> Result<(), SubmitError> {
    let db = Arc::clone(&db);
    submit_review_with(&SystemClients, &db, pr_id, head, verdict, anyway).await
}

#[cfg(test)]
#[path = "review_draft_tests.rs"]
mod review_draft_tests;
