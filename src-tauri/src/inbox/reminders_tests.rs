//! I14 (#135): fixed-clock due reminder queries preserve Waiting membership.

use rusqlite::{Connection, params};

use super::due_waiting_reminders;
use crate::db::{open_in_memory, reminders::set_pr_reminder};
use crate::inbox::store::recompute_derived;

const NOW: &str = "2026-11-22T12:00:00Z";

fn fixture() -> Connection {
    let mut conn = open_in_memory().unwrap();
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'tom');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'app', 'acme/app');",
    )
    .unwrap();
    for (id, number) in [("W1", 1), ("W2", 2), ("N1", 3)] {
        conn.execute(
            "INSERT INTO pull_request (node_id, repo_id, number, title, url, author_login,
                 state, is_draft, created_at, remote_updated_at, summary_fetched_at)
             VALUES (?1, 1, ?2, ?1, 'https://example.invalid/' || ?1, 'alice',
                 'OPEN', 0, ?3, ?3, ?3)",
            params![id, number, NOW],
        )
        .unwrap();
    }
    {
        let tx = conn.transaction().unwrap();
        recompute_derived(&tx, &["W1".into(), "W2".into(), "N1".into()], "tom", NOW).unwrap();
        tx.commit().unwrap();
    }
    conn.execute(
        "UPDATE pr_derived SET bucket = 'WAITING' WHERE pr_id IN ('W1', 'W2')",
        [],
    )
    .unwrap();
    conn.execute(
        "UPDATE pr_derived SET bucket = 'NEEDS_ME' WHERE pr_id = 'N1'",
        [],
    )
    .unwrap();
    set_pr_reminder(&conn, "W1", "2026-11-22T11:00:00Z", NOW).unwrap();
    set_pr_reminder(&conn, "W2", "2026-11-23T11:00:00Z", NOW).unwrap();
    set_pr_reminder(&conn, "N1", "2026-11-22T10:00:00Z", NOW).unwrap();
    conn
}

fn ids(rows: Vec<crate::inbox::InboxItem>) -> Vec<String> {
    rows.into_iter().map(|row| row.node_id).collect()
}

#[test]
fn i14_due_query_returns_every_due_waiting_pr_and_excludes_future() {
    let mut conn = fixture();
    assert_eq!(
        ids(due_waiting_reminders(&mut conn, "tom", NOW).unwrap()),
        ["W1"]
    );
}

#[test]
fn i14_due_query_does_not_change_waiting_bucket_membership() {
    let mut conn = fixture();
    let before = ids(crate::inbox::query::inbox_list(
        &mut conn,
        "tom",
        &crate::inbox::query::InboxFilter::bucket(crate::inbox::query::InboxBucket::Waiting),
    )
    .unwrap());
    let due = ids(due_waiting_reminders(&mut conn, "tom", NOW).unwrap());
    let after = ids(crate::inbox::query::inbox_list(
        &mut conn,
        "tom",
        &crate::inbox::query::InboxFilter::bucket(crate::inbox::query::InboxBucket::Waiting),
    )
    .unwrap());
    assert_eq!(due, ["W1"]);
    assert_eq!(after, before);
    assert_eq!(after, ["W1", "W2"]);
}

#[test]
fn i14_cleared_reminders_disappear_from_due_results() {
    let mut conn = fixture();
    conn.execute("DELETE FROM pr_reminder WHERE pr_id = 'W1'", [])
        .unwrap();
    assert!(
        due_waiting_reminders(&mut conn, "tom", NOW)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn i14_due_query_rejects_an_invalid_clock() {
    let mut conn = fixture();
    assert!(due_waiting_reminders(&mut conn, "tom", "invalid time").is_err());
}
