//! U11: mark_pr_viewed writes only the viewed columns of pr_local_state.

use super::*;
use crate::db::open_in_memory;

const SHA: &str = "0123456789ABCDEF0123456789abcdef01234567";
const AT: &str = "2026-11-20T10:00:00Z";

fn viewed(conn: &Connection, pr: &str) -> Option<(Option<String>, Option<String>)> {
    conn.query_row(
        "SELECT last_viewed_at, last_viewed_sha FROM pr_local_state WHERE pr_id = ?1",
        [pr],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .ok()
}

fn local_rows(conn: &Connection) -> i64 {
    conn.query_row("SELECT COUNT(*) FROM pr_local_state", [], |r| r.get(0))
        .unwrap()
}

#[test]
fn creates_row_when_missing() {
    let conn = open_in_memory().unwrap();
    mark_pr_viewed(&conn, "PR1", AT, SHA).unwrap();
    assert_eq!(
        viewed(&conn, "PR1"),
        Some((Some(AT.into()), Some(SHA.to_ascii_lowercase())))
    );
    let disp: String = conn
        .query_row(
            "SELECT disposition FROM pr_local_state WHERE pr_id='PR1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(disp, "INBOX");
}

#[test]
fn updates_viewed_and_keeps_other_columns() {
    let conn = open_in_memory().unwrap();
    conn.execute_batch(
        "INSERT INTO pr_local_state (pr_id, disposition, snoozed_until, note, last_viewed_at)
         VALUES ('PR1', 'SNOOZED', '2027-01-01T00:00:00Z', 'keep me', '2020-01-01T00:00:00Z');",
    )
    .unwrap();
    mark_pr_viewed(&conn, "PR1", AT, SHA).unwrap();
    let row: (String, Option<String>, Option<String>) = conn
        .query_row(
            "SELECT disposition, snoozed_until, note FROM pr_local_state WHERE pr_id='PR1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(
        row,
        (
            "SNOOZED".into(),
            Some("2027-01-01T00:00:00Z".into()),
            Some("keep me".into())
        )
    );
    assert_eq!(
        viewed(&conn, "PR1"),
        Some((Some(AT.into()), Some(SHA.to_ascii_lowercase())))
    );
}

#[test]
fn writes_no_remote_table() {
    let conn = open_in_memory().unwrap();
    let changes_before = conn.total_changes();
    mark_pr_viewed(&conn, "PR1", AT, SHA).unwrap();
    // Exactly one row changed, and it is the pr_local_state row.
    assert_eq!(conn.total_changes() - changes_before, 1);
    assert_eq!(local_rows(&conn), 1);
    let prs: i64 = conn
        .query_row("SELECT COUNT(*) FROM pull_request", [], |r| r.get(0))
        .unwrap();
    assert_eq!(prs, 0);
}

#[test]
fn bad_or_empty_sha_is_refused_before_any_write_without_echo() {
    let conn = open_in_memory().unwrap();
    conn.execute_batch(
        "INSERT INTO pr_local_state (pr_id, last_viewed_sha) VALUES ('PR2', 'old');",
    )
    .unwrap();
    for bad in [
        "",
        "SECRETzz",
        "abc123",
        &"g".repeat(40),
        &format!("{SHA}0"),
    ] {
        let err = mark_pr_viewed(&conn, "PR1", AT, bad).unwrap_err();
        assert!(
            matches!(
                err,
                DbError::InvalidViewed {
                    field: "last_viewed_sha",
                    ..
                }
            ),
            "{err:?}"
        );
        let shown = format!("{err} {err:?}");
        if !bad.is_empty() {
            assert!(!shown.contains(bad), "refused value echoed: {shown}");
        }
        let err2 = mark_pr_viewed(&conn, "PR2", AT, bad).unwrap_err();
        assert!(matches!(err2, DbError::InvalidViewed { .. }));
    }
    assert_eq!(viewed(&conn, "PR1"), None);
    assert_eq!(viewed(&conn, "PR2"), Some((None, Some("old".into()))));
    assert_eq!(local_rows(&conn), 1);
}

#[test]
fn bad_pr_id_or_timestamp_is_refused() {
    let conn = open_in_memory().unwrap();
    assert!(matches!(
        mark_pr_viewed(&conn, "", AT, SHA),
        Err(DbError::InvalidViewed { field: "pr_id", .. })
    ));
    assert!(matches!(
        mark_pr_viewed(&conn, "PR1", "yesterday", SHA),
        Err(DbError::InvalidViewed {
            field: "last_viewed_at",
            ..
        })
    ));
    assert_eq!(local_rows(&conn), 0);
}
