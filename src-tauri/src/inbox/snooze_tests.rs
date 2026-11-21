//! I12 (#104): `wake_expired_snoozes(now)` returns every PR whose
//! `snoozed_until` is at or before `now` to INBOX and clears
//! `snoozed_until`; a snooze in the future stays SNOOZED; it touches no
//! remote table and needs no sync to have run.

use rusqlite::{Connection, params};

use super::disposition::{mark_done, pin, snooze};
use super::snooze::wake_expired_snoozes;
use crate::db::{DbError, open_in_memory};

const NOW: &str = "2026-11-20T10:00:00Z";
const PAST: &str = "2026-11-20T09:00:00Z";
const ONE_SEC_BEFORE: &str = "2026-11-20T09:59:59Z";
const ONE_SEC_AFTER: &str = "2026-11-20T10:00:01Z";
const FUTURE: &str = "2026-11-21T10:00:00Z";

fn state(conn: &Connection, pr: &str) -> (String, Option<String>) {
    conn.query_row(
        "SELECT disposition, snoozed_until FROM pr_local_state WHERE pr_id = ?1",
        [pr],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .unwrap()
}

/// The whole undoable row: (disposition, pinned, done_at, snoozed_until,
/// handled_until).
type Row = (String, bool, Option<String>, Option<String>, Option<String>);

fn row(conn: &Connection, pr: &str) -> Row {
    conn.query_row(
        "SELECT disposition, pinned, done_at, snoozed_until, handled_until
         FROM pr_local_state WHERE pr_id = ?1",
        [pr],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )
    .unwrap()
}

fn inbox() -> (String, Option<String>) {
    ("INBOX".to_string(), None)
}

fn snoozed(until: &str) -> (String, Option<String>) {
    ("SNOOZED".to_string(), Some(until.to_string()))
}

fn v(xs: &[&str]) -> Vec<String> {
    xs.iter().map(|x| x.to_string()).collect()
}

// --- (1) at or before now: back to INBOX, snoozed_until cleared ---

#[test]
fn every_expired_snooze_returns_to_inbox_and_is_cleared() {
    let mut conn = open_in_memory().unwrap();
    snooze(&mut conn, "P1", PAST).unwrap();
    snooze(&mut conn, "P2", ONE_SEC_BEFORE).unwrap();
    snooze(&mut conn, "P3", NOW).unwrap();
    let woken = wake_expired_snoozes(&mut conn, NOW).unwrap();
    assert_eq!(woken, v(&["P1", "P2", "P3"]));
    for pr in ["P1", "P2", "P3"] {
        assert_eq!(state(&conn, pr), inbox(), "{pr}");
    }
}

#[test]
fn a_snooze_ending_exactly_now_wakes() {
    let mut conn = open_in_memory().unwrap();
    snooze(&mut conn, "P1", NOW).unwrap();
    assert_eq!(wake_expired_snoozes(&mut conn, NOW).unwrap(), v(&["P1"]));
    assert_eq!(state(&conn, "P1"), inbox());
}

#[test]
fn sub_second_times_compare_chronologically() {
    let mut conn = open_in_memory().unwrap();
    conn.execute_batch(
        "INSERT INTO pr_local_state (pr_id, disposition, snoozed_until) VALUES
           ('P1', 'SNOOZED', '2026-11-20T10:00:00.250Z'),
           ('P2', 'SNOOZED', '2026-11-20T10:00:00.5Z'),
           ('P3', 'SNOOZED', '2026-11-20T10:00:00.75Z');",
    )
    .unwrap();
    let woken = wake_expired_snoozes(&mut conn, "2026-11-20T10:00:00.500Z").unwrap();
    assert_eq!(woken, v(&["P1", "P2"]));
    assert_eq!(state(&conn, "P3"), snoozed("2026-11-20T10:00:00.75Z"));
}

#[test]
fn waking_keeps_pin_done_at_and_watermark() {
    let mut conn = open_in_memory().unwrap();
    mark_done(&mut conn, "P1", PAST).unwrap();
    pin(&mut conn, "P1").unwrap();
    conn.execute(
        "UPDATE pr_local_state SET handled_until = ?1 WHERE pr_id = 'P1'",
        [PAST],
    )
    .unwrap();
    snooze(&mut conn, "P1", ONE_SEC_BEFORE).unwrap();
    let before = row(&conn, "P1");
    wake_expired_snoozes(&mut conn, NOW).unwrap();
    let after = row(&conn, "P1");
    assert_eq!(
        after,
        (
            "INBOX".to_string(),
            before.1,
            before.2.clone(),
            None,
            before.4.clone()
        )
    );
    assert!(after.1, "still pinned");
    assert_eq!(after.2.as_deref(), Some(PAST), "done_at kept");
    assert_eq!(after.4.as_deref(), Some(PAST), "watermark kept");
}

#[test]
fn waking_twice_is_a_no_op_the_second_time() {
    let mut conn = open_in_memory().unwrap();
    snooze(&mut conn, "P1", PAST).unwrap();
    assert_eq!(wake_expired_snoozes(&mut conn, NOW).unwrap(), v(&["P1"]));
    assert!(wake_expired_snoozes(&mut conn, NOW).unwrap().is_empty());
    assert_eq!(state(&conn, "P1"), inbox());
}

// --- (2) a snooze in the future stays SNOOZED ---

#[test]
fn a_future_snooze_stays_snoozed() {
    let mut conn = open_in_memory().unwrap();
    snooze(&mut conn, "P1", PAST).unwrap();
    snooze(&mut conn, "P2", ONE_SEC_AFTER).unwrap();
    snooze(&mut conn, "P3", FUTURE).unwrap();
    assert_eq!(wake_expired_snoozes(&mut conn, NOW).unwrap(), v(&["P1"]));
    assert_eq!(state(&conn, "P2"), snoozed(ONE_SEC_AFTER));
    assert_eq!(state(&conn, "P3"), snoozed(FUTURE));
    // Once now passes, it wakes too.
    assert_eq!(
        wake_expired_snoozes(&mut conn, FUTURE).unwrap(),
        v(&["P2", "P3"])
    );
}

#[test]
fn done_and_inbox_rows_are_never_touched() {
    let mut conn = open_in_memory().unwrap();
    mark_done(&mut conn, "P1", PAST).unwrap();
    pin(&mut conn, "P2").unwrap();
    // A stray snoozed_until on a non-SNOOZED row is not a snooze.
    conn.execute(
        "UPDATE pr_local_state SET snoozed_until = ?1 WHERE pr_id = 'P1'",
        [PAST],
    )
    .unwrap();
    let p1 = row(&conn, "P1");
    let p2 = row(&conn, "P2");
    assert!(wake_expired_snoozes(&mut conn, NOW).unwrap().is_empty());
    assert_eq!(row(&conn, "P1"), p1);
    assert_eq!(row(&conn, "P2"), p2);
}

#[test]
fn an_unparsable_snooze_time_is_left_alone() {
    let mut conn = open_in_memory().unwrap();
    conn.execute_batch(
        "INSERT INTO pr_local_state (pr_id, disposition, snoozed_until) VALUES
           ('P1', 'SNOOZED', 'tomorrow'),
           ('P2', 'SNOOZED', NULL);",
    )
    .unwrap();
    assert!(wake_expired_snoozes(&mut conn, NOW).unwrap().is_empty());
    assert_eq!(state(&conn, "P1"), snoozed("tomorrow"));
    assert_eq!(state(&conn, "P2").0, "SNOOZED");
}

#[test]
fn a_bad_now_is_refused_and_changes_nothing() {
    let mut conn = open_in_memory().unwrap();
    snooze(&mut conn, "P1", PAST).unwrap();
    for bad in ["", "now", "2026-11-20 10:00:00", "2026-13-01T00:00:00Z"] {
        let err = wake_expired_snoozes(&mut conn, bad).unwrap_err();
        assert!(
            matches!(err, DbError::InvalidLocalState { field: "now", .. }),
            "{bad:?}: {err:?}"
        );
        assert!(!err.to_string().contains("2026-11-20 10"), "{err}");
    }
    assert_eq!(state(&conn, "P1"), snoozed(PAST));
}

// --- (3) no remote table, no sync needed ---

/// Every row of every table except `pr_local_state`, as text.
fn dump_except_local(conn: &Connection) -> Vec<String> {
    let tables: Vec<String> = conn
        .prepare(
            "SELECT name FROM sqlite_master
             WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND name <> 'pr_local_state'
             ORDER BY name",
        )
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(tables.iter().any(|t| t == "pull_request"));
    let mut out = Vec::new();
    for t in tables {
        let mut stmt = conn.prepare(&format!("SELECT * FROM \"{t}\"")).unwrap();
        let n = stmt.column_count();
        let rows = stmt
            .query_map([], |r| {
                let cells: Vec<String> = (0..n)
                    .map(|i| format!("{:?}", r.get_ref(i).unwrap()))
                    .collect();
                Ok(format!("{t}: {}", cells.join("|")))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        out.extend(rows);
    }
    out.sort();
    out
}

#[test]
fn it_touches_no_remote_table() {
    let mut conn = open_in_memory().unwrap();
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'tom');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'web', 'acme/web');",
    )
    .unwrap();
    conn.execute(
        "INSERT INTO pull_request (node_id, repo_id, number, title, url, author_login, state,
             is_draft, head_sha, ci_state, created_at, remote_updated_at, summary_fetched_at)
         VALUES ('P1', 1, 1, 'P1', 'https://example.invalid/P1', 'alice', 'OPEN', 0,
             ?1, 'SUCCESS', ?2, ?2, ?2)",
        params!["b".repeat(40), PAST],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO pr_event (id, pr_id, kind, actor_login, actor_is_bot, occurred_at)
         VALUES ('e1', 'P1', 'COMMENT', 'alice', 0, ?1)",
        [PAST],
    )
    .unwrap();
    snooze(&mut conn, "P1", PAST).unwrap();
    let before = dump_except_local(&conn);
    assert!(before.iter().any(|r| r.starts_with("pull_request: ")));
    assert_eq!(wake_expired_snoozes(&mut conn, NOW).unwrap(), v(&["P1"]));
    assert_eq!(dump_except_local(&conn), before);
    assert_eq!(state(&conn, "P1"), inbox());
}

#[test]
fn it_needs_no_sync_to_have_run() {
    // A fresh database: no account, PR, sync_state or derived row.
    let mut conn = open_in_memory().unwrap();
    let synced: i64 = conn
        .query_row("SELECT count(*) FROM sync_state", [], |r| r.get(0))
        .unwrap();
    assert_eq!(synced, 0);
    snooze(&mut conn, "P1", PAST).unwrap();
    assert_eq!(wake_expired_snoozes(&mut conn, NOW).unwrap(), v(&["P1"]));
    assert_eq!(state(&conn, "P1"), inbox());
}

#[test]
fn an_empty_database_wakes_nothing() {
    let mut conn = open_in_memory().unwrap();
    assert!(wake_expired_snoozes(&mut conn, NOW).unwrap().is_empty());
}
