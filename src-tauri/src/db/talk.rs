//! U78: the text people wrote about a PR, in full: its description, review
//! summaries and general comments, as Markdown. Written by the detail sync
//! after the rows it belongs to, in the same transaction.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, params};

use super::detail::{is_node_id, is_timestamp};
use super::{DbError, DbResult};

/// GitHub takes no longer text than this.
const LONGEST: usize = 65_536;

/// What the detail sync read for one PR. Texts are by the id of their review
/// or comment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Talk<'a> {
    pub body: &'a str,
    pub reviews: Vec<(&'a str, &'a str)>,
    pub comments: Vec<(&'a str, &'a str)>,
    pub threads_total: Option<u64>,
    pub comments_total: Option<u64>,
    pub is_fork: bool,
}

/// One stored review summary or general comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub id: String,
    pub author: Option<String>,
    pub body: String,
    /// Only the preview is stored yet.
    pub cut: bool,
    pub at: String,
    /// The review's state; `None` for a comment.
    pub review: Option<String>,
    pub url: Option<String>,
    /// By someone else, since I last read the conversation (U81).
    pub fresh: bool,
}

/// What is stored of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stored {
    /// The PR's description; `None` until it was read.
    pub body: Option<String>,
    /// Oldest first; reviews without a summary are left out.
    pub said: Vec<Said>,
    /// GitHub has older comments than these.
    pub more: bool,
    pub threads_total: Option<u32>,
}

/// Without control characters but for line breaks and tabs.
fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .take(LONGEST)
        .collect()
}

pub fn store(conn: &Connection, pr_id: &str, t: &Talk<'_>) -> DbResult<()> {
    let total = |n: Option<u64>| n.and_then(|n| u32::try_from(n).ok());
    conn.execute(
        "UPDATE pull_request SET body = ?2, threads_total = ?3, comments_total = ?4, is_fork = ?5
          WHERE node_id = ?1",
        params![
            pr_id,
            clean(t.body),
            total(t.threads_total),
            total(t.comments_total),
            t.is_fork
        ],
    )?;
    for (table, texts) in [("review", &t.reviews), ("comment", &t.comments)] {
        let mut st = conn.prepare_cached(&format!(
            "UPDATE {table} SET body = ?3 WHERE id = ?2 AND pr_id = ?1"
        ))?;
        for (id, text) in texts {
            st.execute(params![pr_id, id, clean(text)])?;
        }
    }
    Ok(())
}

pub fn load(conn: &Connection, pr_id: &str) -> DbResult<Stored> {
    let said: Vec<Said> = conn
        .prepare_cached(
            "WITH t AS (
             SELECT id, author_login, body, 0, submitted_at AS at, state, NULL AS url FROM review
              WHERE pr_id = ?1 AND state <> 'PENDING' AND submitted_at IS NOT NULL
                AND trim(coalesce(body, ''), char(9, 10, 32)) <> ''
             UNION ALL
             SELECT id, author_login, coalesce(body, body_preview, ''), body IS NULL,
                    created_at, NULL, url FROM comment
              WHERE pr_id = ?1 AND thread_id IS NULL)
             SELECT t.*, coalesce(at > (SELECT max(seen_at) FROM talk_seen
                                         WHERE pr_id = ?1 AND part IN ('', 'talk')), 0)
                      AND lower(coalesce(author_login, '')) <> coalesce(
                            (SELECT lower(login) FROM v_pr_me WHERE pr_id = ?1), '')
               FROM t ORDER BY at, id",
        )?
        .query_map([pr_id], |r| {
            Ok(Said {
                id: r.get(0)?,
                author: r.get(1)?,
                body: r.get(2)?,
                cut: r.get(3)?,
                at: r.get(4)?,
                review: r.get(5)?,
                url: r.get(6)?,
                fresh: r.get(7)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    let (body, threads_total, comments_total): (_, _, Option<u32>) = conn
        .query_row(
            "SELECT body, threads_total, comments_total FROM pull_request WHERE node_id = ?1",
            [pr_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .unwrap_or_default();
    let comments = said.iter().filter(|s| s.review.is_none()).count();
    Ok(Stored {
        body,
        more: comments_total.is_some_and(|n| n as usize > comments),
        said,
        threads_total,
    })
}

/// How many comments others wrote in each thread since I last read it, or
/// since I first looked at the PR (U81). Threads without any are left out.
pub fn fresh_in_threads(conn: &Connection, pr_id: &str) -> DbResult<HashMap<String, u32>> {
    Ok(conn
        .prepare_cached(
            "SELECT c.thread_id, count(*) FROM comment c
               JOIN talk_seen first ON first.pr_id = c.pr_id AND first.part = ''
               LEFT JOIN talk_seen s ON s.pr_id = c.pr_id AND s.part = c.thread_id
              WHERE c.pr_id = ?1 AND c.thread_id IS NOT NULL
                AND c.created_at > max(first.seen_at, coalesce(s.seen_at, ''))
                AND lower(coalesce(c.author_login, '')) <> coalesce(
                      (SELECT lower(login) FROM v_pr_me WHERE pr_id = ?1), '')
              GROUP BY c.thread_id",
        )?
        .query_map([pr_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?)
}

/// Notes when I first looked at the PR; a later look changes nothing.
pub fn first_look(conn: &Connection, pr_id: &str, at: &str) -> DbResult<()> {
    conn.execute(
        "INSERT INTO talk_seen (pr_id, part, seen_at)
         SELECT node_id, '', ?2 FROM pull_request WHERE node_id = ?1
         ON CONFLICT(pr_id, part) DO NOTHING",
        params![pr_id, at],
    )?;
    Ok(())
}

/// I read the conversation, or the thread `part`, up to `at`. Never goes back.
pub fn mark_seen(conn: &Connection, pr_id: &str, part: Option<&str>, at: &str) -> DbResult<()> {
    let refuse = |field, why| Err(DbError::InvalidViewed { field, why });
    if !is_node_id(pr_id) || part.is_some_and(|p| !is_node_id(p)) {
        return refuse("pr_id", "not a node id");
    }
    if !is_timestamp(at) {
        return refuse("seen_at", "not a timestamp");
    }
    first_look(conn, pr_id, at)?;
    conn.execute(
        "INSERT INTO talk_seen (pr_id, part, seen_at)
         SELECT node_id, ?2, ?3 FROM pull_request WHERE node_id = ?1
         ON CONFLICT(pr_id, part) DO UPDATE SET seen_at = max(seen_at, excluded.seen_at)",
        params![pr_id, part.unwrap_or("talk"), at],
    )?;
    Ok(())
}
