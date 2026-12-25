//! U76: the stack a PR is in: open PRs of one repo that build on each other,
//! each one's base being the head branch of the one below. From stored data.

use std::collections::HashSet;
use std::sync::Arc;

use serde::Serialize;
use specta::Type;
use tauri::State;

use super::review::ReviewError;
use crate::db::review as store;
use crate::db::{Db, DbResult};

/// Longer than any real stack.
const MOST: usize = 50;

/// One PR of a stack, the lowest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct StackPr {
    pub node_id: String,
    pub repo_id: i32,
    pub repo_full_name: String,
    pub number: i32,
    pub title: String,
    /// I reviewed this very version, here or on GitHub.
    pub reviewed: bool,
}

struct Row {
    id: String,
    head: String,
    base: String,
    sha: Option<String>,
    pr: StackPr,
}

fn open_prs(c: &rusqlite::Connection, pr_id: &str) -> DbResult<Vec<Row>> {
    Ok(c.prepare(
        // Nothing here builds on a fork's branch, whatever it is called; one
        // into a branch of its own name is a fork's for sure.
        "SELECT p.node_id,
                CASE WHEN p.is_fork = 1 OR p.head_ref = p.base_ref THEN '' ELSE p.head_ref END,
                p.base_ref, p.head_sha, p.repo_id, r.full_name, p.number,
                p.title
           FROM pull_request p JOIN repo r ON r.id = p.repo_id
          WHERE p.repo_id = (SELECT repo_id FROM pull_request WHERE node_id = ?1)
            AND p.state = 'OPEN' AND p.head_ref IS NOT NULL AND p.base_ref IS NOT NULL
            AND p.head_ref <> coalesce(r.default_branch, '')
          ORDER BY p.number",
    )?
    .query_map([pr_id], |r| {
        let id: String = r.get(0)?;
        Ok(Row {
            head: r.get(1)?,
            base: r.get(2)?,
            sha: r.get(3)?,
            pr: StackPr {
                node_id: id.clone(),
                repo_id: r.get(4)?,
                repo_full_name: r.get(5)?,
                number: r.get(6)?,
                title: r.get(7)?,
                reviewed: false,
            },
            id,
        })
    })?
    .collect::<Result<_, _>>()?)
}

/// The PRs of the stack `pr_id` is in, from the lowest up; those on the same
/// PR follow it by number. Empty when it stands alone.
pub fn stack_with(db: &Db, pr_id: &str) -> Result<Vec<StackPr>, ReviewError> {
    let out = db.read(|c| {
        let rows = open_prs(c, pr_id)?;
        let Some(mut low) = rows.iter().find(|r| r.id == pr_id) else {
            return Ok(Vec::new());
        };
        // Down to the lowest, unless branches go in a circle.
        let mut seen = HashSet::from([low.id.as_str()]);
        while let Some(below) = rows.iter().find(|r| r.head == low.base) {
            if !seen.insert(&below.id) {
                return Ok(Vec::new());
            }
            low = below;
        }
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut todo = vec![low];
        while let Some(r) = todo.pop() {
            if out.len() == MOST || !seen.insert(r.id.as_str()) {
                continue;
            }
            let last = [
                store::reviewed(c, &r.id)?,
                store::my_github_review(c, &r.id)?,
            ];
            let mut pr = r.pr.clone();
            pr.reviewed = last.iter().flatten().any(|m| {
                r.sha
                    .as_deref()
                    .is_some_and(|s| m.head.eq_ignore_ascii_case(s))
            });
            out.push(pr);
            todo.extend(rows.iter().rev().filter(|n| n.base == r.head));
        }
        Ok(out)
    })?;
    Ok(if out.len() > 1 { out } else { Vec::new() })
}

/// The stack the PR is in, from the lowest PR up; empty when there is none.
#[tauri::command]
#[specta::specta]
pub fn pr_stack(db: State<'_, Arc<Db>>, pr_id: String) -> Result<Vec<StackPr>, ReviewError> {
    stack_with(&db, &pr_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PRs as (number, head branch, base branch) in a repo with branch `main`;
    /// a head `fork:x` is branch `x` of a fork.
    fn numbers(tag: &str, prs: &[(i32, &str, &str)], of: i32) -> Vec<i32> {
        let dir = std::env::temp_dir().join(format!("octoloco-stack-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Db::open(&dir.join("t.db")).unwrap();
        db.write(|c| {
            c.execute_batch(
                "INSERT INTO account (id, login) VALUES (1, 'tom');
                 INSERT INTO me (id, login) VALUES (1, 'tom');
                 INSERT INTO org (id, account_id, login) VALUES (1, 1, 'o');
                 INSERT INTO repo (id, org_id, name, full_name, default_branch)
                 VALUES (1, 1, 'r', 'o/r', 'main');",
            )?;
            for (n, head, base) in prs {
                let fork = head.starts_with("fork:");
                let head = head.trim_start_matches("fork:");
                c.execute(
                    "INSERT INTO pull_request (node_id, repo_id, number, title, url, state,
                         head_ref, base_ref, head_sha, created_at, remote_updated_at,
                         summary_fetched_at, is_fork)
                     VALUES (?1, 1, ?2, 't', 'u', 'OPEN', ?3, ?4, ?5, 't', 't', 't', ?6)",
                    rusqlite::params![format!("PR_{n}"), n, head, base, "a".repeat(40), fork],
                )?;
            }
            let mark = store::Reviewed {
                head: "a".repeat(40),
                at: "2026-12-01T00:00:00Z".into(),
            };
            store::set_reviewed(c, "PR_1", Some(&mark))
        })
        .unwrap();
        let got = stack_with(&db, &format!("PR_{of}")).unwrap();
        for p in &got {
            assert_eq!(p.reviewed, p.number == 1);
        }
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
        got.iter().map(|p| p.number).collect()
    }

    #[test]
    fn a_stack_is_listed_from_the_lowest_up_from_any_of_its_prs() {
        let prs = [
            (3, "c", "b"),
            (1, "a", "main"),
            (2, "b", "a"),
            (4, "side", "a"),
            (9, "other", "main"),
        ];
        for of in [1, 2, 3, 4] {
            assert_eq!(numbers("chain", &prs, of), [1, 2, 3, 4]);
        }
        assert!(numbers("chain", &prs, 9).is_empty());
    }

    #[test]
    fn a_fork_s_main_and_circles_make_no_stack() {
        let fork = [(1, "main", "main"), (2, "x", "main"), (3, "y", "main")];
        assert!(numbers("fork", &fork, 2).is_empty());
        // Its `develop` is not the one here, known as a fork's or not yet.
        for head in ["fork:develop", "develop"] {
            let fork = [(1, head, "develop"), (2, "x", "develop")];
            assert!(numbers("fork2", &fork, 2).is_empty());
        }
        let fork = [(1, "fork:develop", "main"), (2, "x", "develop")];
        assert!(numbers("fork3", &fork, 2).is_empty());
        // But a fork's PR may be the top of a stack.
        let top = [(1, "a", "main"), (2, "fork:x", "a")];
        assert_eq!(numbers("fork4", &top, 2), [1, 2]);
        let circle = [(1, "a", "b"), (2, "b", "a")];
        assert!(numbers("circle", &circle, 1).is_empty());
    }
}
