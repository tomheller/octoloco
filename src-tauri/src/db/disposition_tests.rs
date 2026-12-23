//! Done, snooze, pin and undo on pr_local_state.

use super::*;
use crate::db::open_in_memory;

const NOW: &str = "2026-11-20T10:00:00Z";
const EV: &str = "2026-11-20T09:00:00Z";
const LATER: &str = "2026-11-21T08:00:00Z";

fn state(conn: &Connection, pr: &str) -> LocalSnapshot {
    let tx = conn.unchecked_transaction().unwrap();
    snapshot(&tx, pr).unwrap()
}

fn viewed_and_note(
    conn: &Connection,
    pr: &str,
) -> (Option<String>, Option<String>, Option<String>) {
    conn.query_row(
        "SELECT last_viewed_at, last_viewed_sha, note FROM pr_local_state WHERE pr_id = ?1",
        [pr],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )
    .unwrap()
}

fn seed_viewed(conn: &Connection) {
    conn.execute_batch(
        "INSERT INTO pr_local_state (pr_id, last_viewed_at, last_viewed_sha, note)
         VALUES ('PR1', '2026-01-01T00:00:00Z', 'abc', 'keep');",
    )
    .unwrap();
}

#[test]
fn done_creates_row_and_returns_defaults() {
    let mut conn = open_in_memory().unwrap();
    let prior = mark_done(&mut conn, "PR9", NOW, Some(EV)).unwrap();
    assert_eq!(prior, LocalSnapshot::default());
    let s = state(&conn, "PR9");
    assert_eq!(s.disposition, Disposition::Done);
    assert_eq!(s.done_at.as_deref(), Some(NOW));
    assert_eq!(s.handled_until.as_deref(), Some(EV));
}

#[test]
fn each_action_returns_the_prior_snapshot() {
    let mut conn = open_in_memory().unwrap();
    seed_viewed(&conn);
    let p0 = snooze(&mut conn, "PR1", LATER, None).unwrap();
    assert_eq!(p0, LocalSnapshot::default());
    let p1 = set_pinned(&mut conn, "PR1", true).unwrap();
    assert_eq!(p1.disposition, Disposition::Snoozed);
    assert_eq!(p1.snoozed_until.as_deref(), Some(LATER));
    assert!(!p1.pinned);
    let p2 = mark_done(&mut conn, "PR1", NOW, Some(EV)).unwrap();
    assert!(p2.pinned);
    assert_eq!(p2.disposition, Disposition::Snoozed);
    let p3 = set_pinned(&mut conn, "PR1", false).unwrap();
    assert_eq!(p3.disposition, Disposition::Done);
    assert_eq!(p3.done_at.as_deref(), Some(NOW));
    assert_eq!(p3.handled_until.as_deref(), Some(EV));
    assert_eq!(p3.snoozed_until, None);
    assert!(p3.pinned);
    assert!(!state(&conn, "PR1").pinned);
}

#[test]
fn restore_writes_snapshot_back_exactly() {
    let mut conn = open_in_memory().unwrap();
    seed_viewed(&conn);
    set_pinned(&mut conn, "PR1", true).unwrap();
    let before = snooze(&mut conn, "PR1", LATER, None).unwrap();
    let mid = mark_done(&mut conn, "PR1", NOW, Some(EV)).unwrap();
    let replaced = restore_local_state(&mut conn, "PR1", &mid).unwrap();
    assert_eq!(state(&conn, "PR1"), mid);
    assert_eq!(replaced.disposition, Disposition::Done);
    restore_local_state(&mut conn, "PR1", &before).unwrap();
    assert_eq!(state(&conn, "PR1"), before);
    assert_eq!(
        viewed_and_note(&conn, "PR1"),
        (
            Some("2026-01-01T00:00:00Z".into()),
            Some("abc".into()),
            Some("keep".into())
        )
    );
}

#[test]
fn no_remote_table_or_viewed_column_is_touched() {
    let mut conn = open_in_memory().unwrap();
    seed_viewed(&conn);
    let before = conn.total_changes();
    mark_done(&mut conn, "PR1", NOW, None).unwrap();
    snooze(&mut conn, "PR1", LATER, None).unwrap();
    set_pinned(&mut conn, "PR1", true).unwrap();
    restore_local_state(&mut conn, "PR1", &LocalSnapshot::default()).unwrap();
    // One row changed per action, all on pr_local_state.
    assert_eq!(conn.total_changes() - before, 4);
    let remote: i64 = conn
        .query_row(
            "SELECT (SELECT COUNT(*) FROM pull_request) + (SELECT COUNT(*) FROM pr_event)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(remote, 0);
    assert_eq!(
        viewed_and_note(&conn, "PR1"),
        (
            Some("2026-01-01T00:00:00Z".into()),
            Some("abc".into()),
            Some("keep".into())
        )
    );
}

#[test]
fn bad_input_is_refused_before_any_write_without_echo() {
    let mut conn = open_in_memory().unwrap();
    let bad = "SECRET when";
    for err in [
        mark_done(&mut conn, "PR1", bad, None).unwrap_err(),
        mark_done(&mut conn, "PR1", NOW, Some(bad)).unwrap_err(),
        snooze(&mut conn, "PR1", bad, None).unwrap_err(),
        set_pinned(&mut conn, "", true).unwrap_err(),
        restore_local_state(
            &mut conn,
            "PR1",
            &LocalSnapshot {
                done_at: Some(bad.into()),
                ..LocalSnapshot::default()
            },
        )
        .unwrap_err(),
    ] {
        assert!(matches!(err, DbError::InvalidLocalState { .. }), "{err:?}");
        assert!(!format!("{err} {err:?}").contains("SECRET"));
    }
    let rows: i64 = conn
        .query_row("SELECT COUNT(*) FROM pr_local_state", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows, 0);
}
