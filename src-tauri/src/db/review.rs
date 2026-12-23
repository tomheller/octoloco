//! What the review view remembers (U59, U60): files marked viewed, the head
//! last marked reviewed, and what the clone fetched last. Local state only.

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
