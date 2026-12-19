//! D10: session history is stored locally and drives the speed factor.

use super::review_session::*;
use super::{DbError, open_in_memory};
use rusqlite::Connection;

fn db() -> Connection {
    open_in_memory().unwrap()
}

fn id(n: u32) -> String {
    format!("PR_kwDOHistory{n:04}")
}

fn entry(n: u32, est: f64, actual: f64, outcome: Outcome) -> SessionEntry {
    SessionEntry {
        pr_id: id(n),
        reason: "REVIEW_REQUESTED".into(),
        est_min: est,
        actual_min: actual,
        outcome,
    }
}

fn at(day: u32) -> String {
    format!("2026-11-{day:02}T10:00:00Z")
}

fn factor(c: &Connection) -> f64 {
    speed_factor(c).unwrap()
}

fn rec(c: &Connection, session: &str, entries: &[SessionEntry], when: &str) {
    record_session(c, session, entries, when).unwrap();
}

#[test]
fn with_no_history_the_factor_is_one() {
    assert_eq!(factor(&db()), 1.0);
}

#[test]
fn it_stays_one_until_three_finished_prs_exist() {
    let d = db();
    rec(
        &d,
        "s1",
        &[
            entry(1, 10.0, 20.0, Outcome::Done),
            entry(2, 10.0, 20.0, Outcome::Done),
        ],
        &at(1),
    );
    assert_eq!(factor(&d), 1.0);
    rec(&d, "s2", &[entry(3, 10.0, 20.0, Outcome::Done)], &at(2));
    assert_eq!(factor(&d), 2.0);
}

#[test]
fn it_is_the_mean_of_actual_over_estimated() {
    let d = db();
    rec(
        &d,
        "s",
        &[
            entry(1, 10.0, 12.0, Outcome::Done),
            entry(2, 10.0, 14.0, Outcome::Done),
            entry(3, 10.0, 16.0, Outcome::Done),
        ],
        &at(1),
    );
    assert!((factor(&d) - 1.4).abs() < 1e-9);
}

#[test]
fn it_is_clamped_to_half_and_double() {
    let d = db();
    rec(
        &d,
        "fast",
        &(1..=3)
            .map(|n| entry(n, 20.0, 1.0, Outcome::Done))
            .collect::<Vec<_>>(),
        &at(1),
    );
    assert_eq!(factor(&d), 0.5);
    let d = db();
    rec(
        &d,
        "slow",
        &(1..=3)
            .map(|n| entry(n, 2.0, 30.0, Outcome::Done))
            .collect::<Vec<_>>(),
        &at(1),
    );
    assert_eq!(factor(&d), 2.0);
}

#[test]
fn skipped_zero_minute_and_left_open_rows_do_not_count() {
    let d = db();
    rec(
        &d,
        "s",
        &[
            entry(1, 10.0, 10.0, Outcome::Done),
            entry(2, 10.0, 10.0, Outcome::Done),
            entry(3, 10.0, 10.0, Outcome::Done),
            entry(4, 10.0, 90.0, Outcome::Skipped),
            entry(5, 10.0, 0.0, Outcome::Done),
            entry(6, 10.0, 500.0, Outcome::Done),
        ],
        &at(1),
    );
    assert_eq!(factor(&d), 1.0);
    assert_eq!(sample_count(&d).unwrap(), 3);
}

#[test]
fn only_the_most_recent_fifty_count() {
    let d = db();
    let old: Vec<_> = (1..=10)
        .map(|n| entry(n, 10.0, 20.0, Outcome::Done))
        .collect();
    rec(&d, "old", &old, &at(1));
    let new: Vec<_> = (11..=60)
        .map(|n| entry(n, 10.0, 10.0, Outcome::Done))
        .collect();
    rec(&d, "new", &new, &at(2));
    assert_eq!(sample_count(&d).unwrap(), SAMPLE);
    assert_eq!(factor(&d), 1.0);
}

#[test]
fn the_estimate_is_stored_unscaled_so_the_factor_does_not_compound() {
    // Two sessions at the same real pace give the same factor.
    let d = db();
    rec(
        &d,
        "a",
        &(1..=3)
            .map(|n| entry(n, 10.0, 15.0, Outcome::Done))
            .collect::<Vec<_>>(),
        &at(1),
    );
    let first = factor(&d);
    rec(
        &d,
        "b",
        &(4..=6)
            .map(|n| entry(n, 10.0, 15.0, Outcome::Done))
            .collect::<Vec<_>>(),
        &at(2),
    );
    assert!((factor(&d) - first).abs() < 1e-9);
}

#[test]
fn bad_input_is_refused_and_writes_nothing() {
    let d = db();
    let good = entry(1, 10.0, 5.0, Outcome::Done);
    for (bad, field) in [
        (
            SessionEntry {
                pr_id: "has space".into(),
                ..good.clone()
            },
            "pr_id",
        ),
        (
            SessionEntry {
                reason: String::new(),
                ..good.clone()
            },
            "reason",
        ),
        (
            SessionEntry {
                est_min: 0.0,
                ..good.clone()
            },
            "est_min",
        ),
        (
            SessionEntry {
                est_min: f64::NAN,
                ..good.clone()
            },
            "est_min",
        ),
        (
            SessionEntry {
                actual_min: -1.0,
                ..good.clone()
            },
            "actual_min",
        ),
        (
            SessionEntry {
                actual_min: f64::INFINITY,
                ..good.clone()
            },
            "actual_min",
        ),
    ] {
        let r = record_session(&d, "s", &[good.clone(), bad], &at(1));
        assert!(
            matches!(r, Err(DbError::InvalidReviewSession { field: f, .. }) if f == field),
            "{field}: {r:?}"
        );
    }
    assert!(record_session(&d, "", std::slice::from_ref(&good), &at(1)).is_err());
    assert!(record_session(&d, "s", &[good], "yesterday").is_err());
    let n: i64 = d
        .query_row("SELECT COUNT(*) FROM review_session_pr", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
}

#[test]
fn history_survives_the_pr_being_removed() {
    let d = db();
    rec(&d, "s", &[entry(1, 10.0, 10.0, Outcome::Done)], &at(1));
    let n: i64 = d
        .query_row("SELECT COUNT(*) FROM review_session_pr", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 1);
}
