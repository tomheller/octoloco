//! I10 (#102): mark_done, snooze, pin, unpin and undo on pr_local_state.
//! Every check reads the stored row back with plain SQL and compares exact
//! values.

use rusqlite::{Connection, params};

use super::disposition::{Undo, latest_event_time, mark_done, pin, snooze, undo, unpin};
use crate::db::disposition::{Disposition, LocalSnapshot};
use crate::db::open_in_memory;

const HEAD: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const CREATED: &str = "2026-11-01T00:00:00Z";
const E1: &str = "2026-11-18T09:00:00Z";
const E2: &str = "2026-11-19T15:30:00Z";
const E3: &str = "2026-11-19T08:00:00Z";
const OTHER_PR_EVENT: &str = "2026-11-20T09:59:00Z";
const NOW: &str = "2026-11-20T10:00:00Z";
const LATER: &str = "2026-11-21T08:00:00Z";
const LATER2: &str = "2026-11-22T08:00:00Z";

/// A stored `pr_local_state` row: (disposition, pinned, done_at,
/// snoozed_until, handled_until).
type Row = (String, i64, Option<String>, Option<String>, Option<String>);

fn row(conn: &Connection, pr: &str) -> Option<Row> {
    conn.query_row(
        "SELECT disposition, pinned, done_at, snoozed_until, handled_until
         FROM pr_local_state WHERE pr_id = ?1",
        [pr],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )
    .ok()
}

fn s(x: &str) -> Option<String> {
    Some(x.to_string())
}

fn add_pr(conn: &Connection, id: &str) {
    conn.execute(
        "INSERT INTO pull_request (node_id, repo_id, number, title, url, author_login, state,
             is_draft, head_sha, ci_state, created_at, remote_updated_at, summary_fetched_at)
         VALUES (?1, 1, CAST(substr(?1, 2) AS INTEGER), ?1, 'https://example.invalid/' || ?1,
             'alice', 'OPEN', 0, ?2, 'SUCCESS', ?3, ?3, ?3)",
        params![id, HEAD, CREATED],
    )
    .unwrap();
}

fn add_event(conn: &Connection, pr: &str, at: &str) {
    conn.execute(
        "INSERT INTO pr_event (id, pr_id, kind, actor_login, actor_is_bot, occurred_at)
         VALUES (?1 || ':' || ?2, ?1, 'COMMENT', 'alice', 0, ?2)",
        params![pr, at],
    )
    .unwrap();
}

/// P1 has three events, inserted out of time order (latest is E2); P2 has
/// one event later than all of P1's; P3 has none.
fn db() -> Connection {
    let conn = open_in_memory().unwrap();
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'tom');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'web', 'acme/web');",
    )
    .unwrap();
    for id in ["P1", "P2", "P3"] {
        add_pr(&conn, id);
    }
    add_event(&conn, "P1", E1);
    add_event(&conn, "P1", E2);
    add_event(&conn, "P1", E3);
    add_event(&conn, "P2", OTHER_PR_EVENT);
    conn
}

fn row_of(d: &str, pinned: i64, done: Option<&str>, snz: Option<&str>, hu: Option<&str>) -> Row {
    (
        d.to_string(),
        pinned,
        done.map(String::from),
        snz.map(String::from),
        hu.map(String::from),
    )
}

// --- mark_done sets handled_until to the latest event time of that PR ---

#[test]
fn latest_event_time_is_per_pr_and_chronological() {
    let conn = db();
    assert_eq!(latest_event_time(&conn, "P1").unwrap(), s(E2));
    assert_eq!(latest_event_time(&conn, "P2").unwrap(), s(OTHER_PR_EVENT));
    assert_eq!(latest_event_time(&conn, "P3").unwrap(), None);
}

#[test]
fn mark_done_sets_handled_until_to_the_prs_latest_event() {
    let mut conn = db();
    let u = mark_done(&mut conn, "P1", NOW).unwrap();
    assert_eq!(
        row(&conn, "P1"),
        Some(row_of("DONE", 0, Some(NOW), None, Some(E2)))
    );
    assert_eq!(
        u,
        Undo {
            pr_id: "P1".into(),
            prior: LocalSnapshot::default(),
        }
    );
    // Another PR is untouched.
    assert_eq!(row(&conn, "P2"), None);
}

#[test]
fn mark_done_without_events_leaves_handled_until_empty() {
    let mut conn = db();
    mark_done(&mut conn, "P3", NOW).unwrap();
    assert_eq!(
        row(&conn, "P3"),
        Some(row_of("DONE", 0, Some(NOW), None, None))
    );
}

#[test]
fn mark_done_again_after_a_new_event_moves_handled_until() {
    let mut conn = db();
    mark_done(&mut conn, "P1", NOW).unwrap();
    add_event(&conn, "P1", LATER);
    mark_done(&mut conn, "P1", LATER2).unwrap();
    assert_eq!(
        row(&conn, "P1"),
        Some(row_of("DONE", 0, Some(LATER2), None, Some(LATER)))
    );
}

#[test]
fn mark_done_clears_a_snooze_and_keeps_the_pin() {
    let mut conn = db();
    pin(&mut conn, "P1").unwrap();
    snooze(&mut conn, "P1", LATER).unwrap();
    mark_done(&mut conn, "P1", NOW).unwrap();
    assert_eq!(
        row(&conn, "P1"),
        Some(row_of("DONE", 1, Some(NOW), None, Some(E2)))
    );
}

// --- snooze, pin and unpin change disposition and the pinned flag ---

#[test]
fn snooze_sets_snoozed_until_and_disposition() {
    let mut conn = db();
    let u = snooze(&mut conn, "P1", LATER).unwrap();
    assert_eq!(
        row(&conn, "P1"),
        Some(row_of("SNOOZED", 0, None, Some(LATER), Some(E2)))
    );
    assert_eq!(u.prior, LocalSnapshot::default());
}

#[test]
fn snooze_a_done_pr_keeps_its_watermark() {
    let mut conn = db();
    mark_done(&mut conn, "P1", NOW).unwrap();
    let u = snooze(&mut conn, "P1", LATER).unwrap();
    assert_eq!(
        row(&conn, "P1"),
        Some(row_of("SNOOZED", 0, Some(NOW), Some(LATER), Some(E2)))
    );
    assert_eq!(u.prior.disposition, Disposition::Done);
    assert_eq!(u.prior.snoozed_until, None);
}

#[test]
fn pin_and_unpin_flip_only_the_pinned_flag() {
    let mut conn = db();
    mark_done(&mut conn, "P1", NOW).unwrap();
    let up = pin(&mut conn, "P1").unwrap();
    assert_eq!(
        row(&conn, "P1"),
        Some(row_of("DONE", 1, Some(NOW), None, Some(E2)))
    );
    assert!(!up.prior.pinned);
    let uu = unpin(&mut conn, "P1").unwrap();
    assert_eq!(
        row(&conn, "P1"),
        Some(row_of("DONE", 0, Some(NOW), None, Some(E2)))
    );
    assert!(uu.prior.pinned);
}

#[test]
fn pin_a_pr_without_a_row_keeps_it_in_the_inbox() {
    let mut conn = db();
    pin(&mut conn, "P3").unwrap();
    assert_eq!(row(&conn, "P3"), Some(row_of("INBOX", 1, None, None, None)));
}

// --- undo restores the state from before the last action ---

#[test]
fn undo_of_each_action_restores_the_prior_row_exactly() {
    // Start from a non-default state so a restore of defaults would show.
    let start = row_of("SNOOZED", 1, Some(CREATED), Some(LATER), Some(E1));
    type Action = fn(&mut Connection) -> Undo;
    let actions: [(&str, Action); 4] = [
        ("mark_done", |c| mark_done(c, "P1", NOW).unwrap()),
        ("snooze", |c| snooze(c, "P1", LATER2).unwrap()),
        ("pin", |c| pin(c, "P1").unwrap()),
        ("unpin", |c| unpin(c, "P1").unwrap()),
    ];
    for (name, act) in actions {
        let mut conn = db();
        conn.execute(
            "INSERT INTO pr_local_state
               (pr_id, disposition, pinned, done_at, snoozed_until, handled_until)
             VALUES ('P1', 'SNOOZED', 1, ?1, ?2, ?3)",
            params![CREATED, LATER, E1],
        )
        .unwrap();
        let u = act(&mut conn);
        undo(&mut conn, &u).unwrap();
        assert_eq!(row(&conn, "P1"), Some(start.clone()), "undo {name}");
    }
}

#[test]
fn undo_reverts_only_the_last_action() {
    let mut conn = db();
    mark_done(&mut conn, "P1", NOW).unwrap();
    let last = snooze(&mut conn, "P1", LATER).unwrap();
    undo(&mut conn, &last).unwrap();
    assert_eq!(
        row(&conn, "P1"),
        Some(row_of("DONE", 0, Some(NOW), None, Some(E2)))
    );
}

#[test]
fn undo_of_mark_done_on_a_fresh_pr_returns_it_to_the_inbox() {
    let mut conn = db();
    let u = mark_done(&mut conn, "P1", NOW).unwrap();
    undo(&mut conn, &u).unwrap();
    assert_eq!(row(&conn, "P1"), Some(row_of("INBOX", 0, None, None, None)));
}

#[test]
fn undoing_an_undo_redoes_the_action() {
    let mut conn = db();
    let u = mark_done(&mut conn, "P1", NOW).unwrap();
    let redo = undo(&mut conn, &u).unwrap();
    assert_eq!(redo.pr_id, "P1");
    assert_eq!(redo.prior.disposition, Disposition::Done);
    assert_eq!(redo.prior.handled_until, s(E2));
    undo(&mut conn, &redo).unwrap();
    assert_eq!(
        row(&conn, "P1"),
        Some(row_of("DONE", 0, Some(NOW), None, Some(E2)))
    );
}

#[test]
fn undo_touches_only_its_own_pr() {
    let mut conn = db();
    pin(&mut conn, "P2").unwrap();
    let u = mark_done(&mut conn, "P1", NOW).unwrap();
    undo(&mut conn, &u).unwrap();
    assert_eq!(row(&conn, "P2"), Some(row_of("INBOX", 1, None, None, None)));
}

// --- refusals write nothing ---

#[test]
fn a_bad_time_or_id_is_refused_and_writes_nothing() {
    let mut conn = db();
    assert!(snooze(&mut conn, "P1", "tomorrow").is_err());
    assert!(mark_done(&mut conn, "P1", "now").is_err());
    assert!(pin(&mut conn, "").is_err());
    assert_eq!(row(&conn, "P1"), None);
    assert_eq!(row(&conn, ""), None);
}
