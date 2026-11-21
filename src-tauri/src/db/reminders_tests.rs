//! I14: reminder due times round-trip, replace, clear, and survive remote upserts.

use super::*;
use crate::db::open_in_memory;

const AT: &str = "2026-11-20T10:00:00Z";
const DUE: &str = "2026-11-25T09:00:00Z";
const DUE2: &str = "2026-11-30T09:00:00Z";

fn seed_pr(conn: &Connection) {
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'alice');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'r', 'acme/r');
         INSERT INTO pull_request (node_id, repo_id, number, title, url, state, created_at,
             remote_updated_at, summary_fetched_at)
           VALUES ('PR1', 1, 1, 'old', 'u', 'OPEN', 't', 't', 't');",
    )
    .unwrap();
}

fn resync(conn: &Connection) {
    conn.execute_batch(
        "INSERT OR REPLACE INTO pull_request (node_id, repo_id, number, title, url, state,
             created_at, remote_updated_at, summary_fetched_at)
           VALUES ('PR1', 1, 1, 'new', 'u', 'OPEN', 't', 't2', 't2');
         DELETE FROM pull_request;
         INSERT INTO pull_request (node_id, repo_id, number, title, url, state,
             created_at, remote_updated_at, summary_fetched_at)
           VALUES ('PR1', 1, 1, 'newer', 'u', 'OPEN', 't', 't3', 't3');",
    )
    .unwrap();
}

#[test]
fn migration_creates_reminder_storage() {
    let conn = open_in_memory().unwrap();
    let n: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='pr_reminder'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 1);
}

#[test]
fn set_then_get_round_trips_per_pr() {
    let conn = open_in_memory().unwrap();
    assert_eq!(get_pr_reminder(&conn, "PR1").unwrap(), None);
    set_pr_reminder(&conn, "PR1", DUE, AT).unwrap();
    set_pr_reminder(&conn, "PR2", DUE2, AT).unwrap();
    assert_eq!(get_pr_reminder(&conn, "PR1").unwrap().as_deref(), Some(DUE));
    assert_eq!(
        get_pr_reminder(&conn, "PR2").unwrap().as_deref(),
        Some(DUE2)
    );
}

#[test]
fn setting_again_replaces_the_value() {
    let conn = open_in_memory().unwrap();
    set_pr_reminder(&conn, "PR1", DUE, AT).unwrap();
    set_pr_reminder(&conn, "PR1", DUE2, "2026-11-21T10:00:00Z").unwrap();
    assert_eq!(
        get_pr_reminder(&conn, "PR1").unwrap().as_deref(),
        Some(DUE2)
    );
    let (n, at): (i64, String) = conn
        .query_row(
            "SELECT count(*), max(updated_at) FROM pr_reminder",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((n, at.as_str()), (1, "2026-11-21T10:00:00Z"));
}

#[test]
fn clear_removes_and_is_a_no_op_when_none() {
    let conn = open_in_memory().unwrap();
    clear_pr_reminder(&conn, "PR1").unwrap();
    set_pr_reminder(&conn, "PR1", DUE, AT).unwrap();
    set_pr_reminder(&conn, "PR2", DUE2, AT).unwrap();
    clear_pr_reminder(&conn, "PR1").unwrap();
    assert_eq!(get_pr_reminder(&conn, "PR1").unwrap(), None);
    assert_eq!(
        get_pr_reminder(&conn, "PR2").unwrap().as_deref(),
        Some(DUE2)
    );
}

#[test]
fn refusals_name_the_field_and_write_nothing() {
    let conn = open_in_memory().unwrap();
    assert!(matches!(
        set_pr_reminder(&conn, "bad id", DUE, AT),
        Err(DbError::InvalidLocalState { field: "pr_id", .. })
    ));
    assert!(matches!(
        set_pr_reminder(&conn, "PR1", "tomorrow", AT),
        Err(DbError::InvalidLocalState {
            field: "due_at",
            ..
        })
    ));
    assert!(matches!(
        set_pr_reminder(&conn, "PR1", DUE, "now"),
        Err(DbError::InvalidLocalState {
            field: "updated_at",
            ..
        })
    ));
    assert!(matches!(
        clear_pr_reminder(&conn, "bad id"),
        Err(DbError::InvalidLocalState { field: "pr_id", .. })
    ));
    assert!(matches!(
        get_pr_reminder(&conn, "bad id"),
        Err(DbError::InvalidLocalState { field: "pr_id", .. })
    ));
    let n: i64 = conn
        .query_row("SELECT count(*) FROM pr_reminder", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
}

#[test]
fn remote_upserts_preserve_reminder() {
    let conn = open_in_memory().unwrap();
    seed_pr(&conn);
    set_pr_reminder(&conn, "PR1", DUE, AT).unwrap();
    resync(&conn);
    assert_eq!(get_pr_reminder(&conn, "PR1").unwrap().as_deref(), Some(DUE));
}

#[test]
fn no_github_path_exists() {
    let src = include_str!("reminders.rs");
    let code = src.split("#[cfg(test)]").next().unwrap();
    for banned in ["github", "reqwest", "graphql", "http", "octocrab"] {
        let hit = code
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .any(|l| l.to_ascii_lowercase().contains(banned));
        assert!(!hit, "reminders.rs must not reference {banned}");
    }
}
