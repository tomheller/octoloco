//! What the review view remembers (U59, U60): files marked viewed, the head
//! last marked reviewed, what the clone fetched last, and the comments and
//! summary not submitted yet (U62). Local state only.

use rusqlite::{Connection, OptionalExtension, params};

use super::detail::{is_node_id, is_timestamp, plain_path};
use super::viewed::is_git_sha;
use super::{DbError, DbResult};

/// A head the user finished reviewing, and when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reviewed {
    pub head: String,
    pub at: String,
}

/// The head and base branch last fetched into the clone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fetched {
    pub head: String,
    pub base: String,
}

fn refuse(field: &'static str, why: &'static str) -> DbError {
    DbError::InvalidLocalState { field, why }
}

fn check_pr(pr_id: &str) -> DbResult<()> {
    if is_node_id(pr_id) {
        Ok(())
    } else {
        Err(refuse("pr_id", "not a node id"))
    }
}

fn check_sha(field: &'static str, sha: &str) -> DbResult<()> {
    if is_git_sha(sha) {
        Ok(())
    } else {
        Err(refuse(field, "not a git sha"))
    }
}

/// Marks `path` viewed as version `blob`, or not viewed when `blob` is `None`.
pub fn set_file_viewed(
    conn: &Connection,
    pr_id: &str,
    path: &str,
    blob: Option<&str>,
    now: &str,
) -> DbResult<()> {
    check_pr(pr_id)?;
    if !plain_path(path) {
        return Err(refuse("path", "not a file path"));
    }
    let Some(blob) = blob else {
        conn.execute(
            "DELETE FROM pr_file_viewed WHERE pr_id = ?1 AND path = ?2",
            [pr_id, path],
        )?;
        return Ok(());
    };
    check_sha("blob", blob)?;
    conn.execute(
        "INSERT INTO pr_file_viewed (pr_id, path, blob, viewed_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(pr_id, path) DO UPDATE SET blob = excluded.blob, viewed_at = excluded.viewed_at",
        params![pr_id, path, blob, now],
    )?;
    Ok(())
}

/// The PR's viewed files as (path, blob).
pub fn viewed_files(conn: &Connection, pr_id: &str) -> DbResult<Vec<(String, String)>> {
    Ok(conn
        .prepare("SELECT path, blob FROM pr_file_viewed WHERE pr_id = ?1")?
        .query_map([pr_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?)
}

/// Records (or with `None` forgets) the head last marked reviewed.
pub fn set_reviewed(conn: &Connection, pr_id: &str, mark: Option<&Reviewed>) -> DbResult<()> {
    check_pr(pr_id)?;
    if let Some(m) = mark {
        check_sha("reviewed_head", &m.head)?;
        if !is_timestamp(&m.at) {
            return Err(refuse("reviewed_at", "not a timestamp"));
        }
    }
    conn.execute(
        "INSERT INTO pr_review (pr_id, reviewed_head, reviewed_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(pr_id) DO UPDATE SET
           reviewed_head = excluded.reviewed_head, reviewed_at = excluded.reviewed_at",
        params![pr_id, mark.map(|m| &m.head), mark.map(|m| &m.at)],
    )?;
    Ok(())
}

/// The head the user marked reviewed in the app.
pub fn reviewed(conn: &Connection, pr_id: &str) -> DbResult<Option<Reviewed>> {
    Ok(conn
        .query_row(
            "SELECT reviewed_head, reviewed_at FROM pr_review
             WHERE pr_id = ?1 AND reviewed_head IS NOT NULL AND reviewed_at IS NOT NULL",
            [pr_id],
            |r| {
                Ok(Reviewed {
                    head: r.get(0)?,
                    at: r.get(1)?,
                })
            },
        )
        .optional()?)
}

/// The commit of my newest submitted review on GitHub, as the sync read it.
pub fn my_github_review(conn: &Connection, pr_id: &str) -> DbResult<Option<Reviewed>> {
    Ok(conn
        .query_row(
            "SELECT commit_sha, submitted_at FROM review
             WHERE pr_id = ?1 AND commit_sha IS NOT NULL AND submitted_at IS NOT NULL
               AND state <> 'PENDING'
               AND lower(author_login) = (SELECT lower(login) FROM v_pr_me WHERE pr_id = ?1)
             ORDER BY submitted_at DESC, id DESC LIMIT 1",
            [pr_id],
            |r| {
                Ok(Reviewed {
                    head: r.get(0)?,
                    at: r.get(1)?,
                })
            },
        )
        .optional()?)
}

pub fn set_fetched(conn: &Connection, pr_id: &str, f: &Fetched) -> DbResult<()> {
    check_pr(pr_id)?;
    check_sha("fetched_head", &f.head)?;
    conn.execute(
        "INSERT INTO pr_review (pr_id, fetched_head, fetched_base) VALUES (?1, ?2, ?3)
         ON CONFLICT(pr_id) DO UPDATE SET
           fetched_head = excluded.fetched_head, fetched_base = excluded.fetched_base",
        params![pr_id, f.head, f.base],
    )?;
    Ok(())
}

pub fn fetched(conn: &Connection, pr_id: &str) -> DbResult<Option<Fetched>> {
    Ok(conn
        .query_row(
            "SELECT fetched_head, fetched_base FROM pr_review
             WHERE pr_id = ?1 AND fetched_head IS NOT NULL AND fetched_base IS NOT NULL",
            [pr_id],
            |r| {
                Ok(Fetched {
                    head: r.get(0)?,
                    base: r.get(1)?,
                })
            },
        )
        .optional()?)
}

/// Most characters of one comment or summary; GitHub takes 65536.
pub const MAX_BODY: usize = 60_000;

/// A comment not submitted yet. `anchor` is the caller's JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftRow {
    pub id: u32,
    pub path: String,
    pub old_blob: Option<String>,
    pub new_blob: Option<String>,
    pub anchor: String,
    pub body: String,
    /// The thread on GitHub it answers.
    pub thread_id: Option<String>,
    /// A note for me, never sent.
    pub private: bool,
    /// The assistant that staged it, until I checked it (U82).
    pub staged_by: Option<String>,
}

/// A comment to store.
#[derive(Debug, Clone, Copy)]
pub struct NewDraft<'a> {
    pub path: &'a str,
    pub old_blob: Option<&'a str>,
    pub new_blob: Option<&'a str>,
    pub anchor: &'a str,
    pub body: &'a str,
    pub thread_id: Option<&'a str>,
    pub private: bool,
    pub staged_by: Option<&'a str>,
}

pub fn check_comment(body: &str) -> DbResult<()> {
    if body.trim().is_empty() {
        return Err(refuse("body", "empty"));
    }
    check_body(body)
}

fn check_body(body: &str) -> DbResult<()> {
    if body.chars().count() > MAX_BODY {
        return Err(refuse("body", "too long"));
    }
    Ok(())
}

/// Stores a new comment and returns its id.
pub fn add_draft(conn: &Connection, pr_id: &str, d: &NewDraft<'_>, now: &str) -> DbResult<u32> {
    check_pr(pr_id)?;
    if !plain_path(d.path) {
        return Err(refuse("path", "not a file path"));
    }
    for b in [d.old_blob, d.new_blob].into_iter().flatten() {
        check_sha("blob", b)?;
    }
    check_comment(d.body)?;
    conn.execute(
        "INSERT INTO review_draft (pr_id, path, old_blob, new_blob, anchor, body, thread_id, is_private, staged_by, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
        params![
            pr_id,
            d.path,
            d.old_blob,
            d.new_blob,
            d.anchor,
            d.body,
            d.thread_id,
            d.private,
            d.staged_by,
            now
        ],
    )?;
    u32::try_from(conn.last_insert_rowid()).map_err(|_| refuse("id", "out of range"))
}

/// Makes a waiting comment a private note, or a note a comment. Either way
/// I looked at it, so it no longer counts as staged.
pub fn set_draft_private(conn: &Connection, pr_id: &str, id: u32, on: bool) -> DbResult<()> {
    let n = conn.execute(
        "UPDATE review_draft SET is_private = ?3, staged_by = NULL WHERE pr_id = ?1 AND id = ?2",
        params![pr_id, id, on],
    )?;
    if n == 1 {
        Ok(())
    } else {
        Err(refuse("id", "no such comment"))
    }
}

/// Whether `thread_id` is a stored thread of this PR.
pub fn has_thread(conn: &Connection, pr_id: &str, thread_id: &str) -> DbResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM review_thread WHERE id = ?2 AND pr_id = ?1)",
        [pr_id, thread_id],
        |r| r.get(0),
    )?)
}

/// Notes what GitHub just confirmed; the next sync reads it again.
pub fn set_thread_resolved(conn: &Connection, thread_id: &str, on: bool) -> DbResult<()> {
    conn.execute(
        "UPDATE review_thread SET is_resolved = ?2 WHERE id = ?1",
        params![thread_id, on],
    )?;
    Ok(())
}

/// Changes a comment's text and, with an `anchor`, where it belongs; it then
/// no longer answers a thread. A staged comment whose text I save is mine from
/// then on; only moving it to the file does not check it.
pub fn update_draft(
    conn: &Connection,
    pr_id: &str,
    id: u32,
    body: &str,
    anchor: Option<&str>,
    now: &str,
) -> DbResult<()> {
    check_comment(body)?;
    let n = conn.execute(
        "UPDATE review_draft SET body = ?3, anchor = coalesce(?4, anchor), updated_at = ?5,
             thread_id = CASE WHEN ?4 IS NULL THEN thread_id END,
             staged_by = CASE WHEN ?4 IS NOT NULL THEN staged_by END
         WHERE pr_id = ?1 AND id = ?2",
        params![pr_id, id, body, anchor, now],
    )?;
    if n == 1 {
        Ok(())
    } else {
        Err(refuse("id", "no such comment"))
    }
}

pub fn delete_draft(conn: &Connection, pr_id: &str, id: u32) -> DbResult<()> {
    conn.execute(
        "DELETE FROM review_draft WHERE pr_id = ?1 AND id = ?2",
        params![pr_id, id],
    )?;
    Ok(())
}

/// Removes a comment an assistant staged, while nobody has checked it. False
/// when there is none such.
pub fn unstage(conn: &Connection, pr_id: &str, id: u32) -> DbResult<bool> {
    let n = conn.execute(
        "DELETE FROM review_draft WHERE pr_id = ?1 AND id = ?2 AND staged_by IS NOT NULL",
        params![pr_id, id],
    )?;
    Ok(n == 1)
}

/// The ids of the comments staged and not checked, oldest first.
pub fn staged_ids(conn: &Connection, pr_id: &str) -> DbResult<Vec<u32>> {
    Ok(conn
        .prepare_cached(
            "SELECT id FROM review_draft WHERE pr_id = ?1 AND staged_by IS NOT NULL ORDER BY id",
        )?
        .query_map([pr_id], |r| r.get(0))?
        .collect::<Result<_, _>>()?)
}

/// The PR's waiting comments, oldest first.
pub fn drafts(conn: &Connection, pr_id: &str) -> DbResult<Vec<DraftRow>> {
    Ok(conn
        .prepare(
            "SELECT id, path, old_blob, new_blob, anchor, body, thread_id, is_private, staged_by FROM review_draft
             WHERE pr_id = ?1 ORDER BY id",
        )?
        .query_map([pr_id], |r| {
            Ok(DraftRow {
                id: r.get(0)?,
                path: r.get(1)?,
                old_blob: r.get(2)?,
                new_blob: r.get(3)?,
                anchor: r.get(4)?,
                body: r.get(5)?,
                thread_id: r.get(6)?,
                private: r.get(7)?,
                staged_by: r.get(8)?,
            })
        })?
        .collect::<Result<_, _>>()?)
}

pub fn set_summary(conn: &Connection, pr_id: &str, body: &str) -> DbResult<()> {
    check_pr(pr_id)?;
    check_body(body)?;
    conn.execute(
        "INSERT INTO pr_review (pr_id, draft_body) VALUES (?1, ?2)
         ON CONFLICT(pr_id) DO UPDATE SET draft_body = excluded.draft_body",
        params![pr_id, Some(body).filter(|b| !b.is_empty())],
    )?;
    Ok(())
}

pub fn summary(conn: &Connection, pr_id: &str) -> DbResult<String> {
    Ok(conn
        .query_row(
            "SELECT draft_body FROM pr_review WHERE pr_id = ?1",
            [pr_id],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten()
        .unwrap_or_default())
}

/// Forgets what a submitted review contained and remembers its head. What was
/// written while it was on its way stays.
pub fn submitted(
    conn: &Connection,
    pr_id: &str,
    ids: &[u32],
    summary_sent: &str,
    mark: &Reviewed,
) -> DbResult<()> {
    let tx = conn.unchecked_transaction()?;
    for id in ids {
        delete_draft(&tx, pr_id, *id)?;
    }
    tx.execute(
        "UPDATE pr_review SET draft_body = NULL WHERE pr_id = ?1 AND draft_body = ?2",
        [pr_id, summary_sent],
    )?;
    set_reviewed(&tx, pr_id, Some(mark))?;
    tx.commit()?;
    Ok(())
}

/// What the checks of `head` said, as JSON, replacing what was kept.
pub fn set_ci_notes(conn: &Connection, pr_id: &str, head: &str, notes: &str) -> DbResult<()> {
    check_pr(pr_id)?;
    check_sha("head", head)?;
    conn.execute(
        "INSERT INTO pr_review (pr_id, ci_head, ci_notes) VALUES (?1, ?2, ?3)
         ON CONFLICT(pr_id) DO UPDATE SET ci_head = excluded.ci_head, ci_notes = excluded.ci_notes",
        [pr_id, head, notes],
    )?;
    Ok(())
}

/// The head and the JSON kept last.
pub fn ci_notes(conn: &Connection, pr_id: &str) -> DbResult<Option<(String, String)>> {
    Ok(conn
        .query_row(
            "SELECT ci_head, ci_notes FROM pr_review
              WHERE pr_id = ?1 AND ci_head IS NOT NULL AND ci_notes IS NOT NULL",
            [pr_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// Ticks a thread off at `at`, or takes the tick away.
pub fn set_thread_done(
    conn: &Connection,
    pr_id: &str,
    thread_id: &str,
    at: Option<&str>,
) -> DbResult<()> {
    check_pr(pr_id)?;
    let Some(at) = at else {
        conn.execute(
            "DELETE FROM thread_done WHERE pr_id = ?1 AND thread_id = ?2",
            [pr_id, thread_id],
        )?;
        return Ok(());
    };
    conn.execute(
        "INSERT INTO thread_done (pr_id, thread_id, done_at, seen_at)
         VALUES (?1, ?2, ?3, (SELECT max(created_at) FROM comment WHERE thread_id = ?2))
         ON CONFLICT(pr_id, thread_id) DO UPDATE SET
           done_at = excluded.done_at, seen_at = excluded.seen_at",
        [pr_id, thread_id, at],
    )?;
    Ok(())
}

/// The threads ticked off that nobody else has answered since.
pub fn done_threads(conn: &Connection, pr_id: &str) -> DbResult<Vec<String>> {
    Ok(conn
        .prepare(
            "SELECT d.thread_id FROM thread_done d
              WHERE d.pr_id = ?1 AND NOT EXISTS (
                SELECT 1 FROM comment c
                 WHERE c.thread_id = d.thread_id
                   AND c.created_at > coalesce(d.seen_at, d.done_at)
                   AND lower(coalesce(c.author_login, '')) <> coalesce(
                     (SELECT lower(login) FROM v_pr_me WHERE pr_id = d.pr_id), ''))",
        )?
        .query_map([pr_id], |r| r.get(0))?
        .collect::<Result<_, _>>()?)
}
