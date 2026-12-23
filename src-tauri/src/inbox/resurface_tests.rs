//! I11 (#103): my own activity never resurfaces a done (or snoozed) PR;
//! someone else's activity after `handled_until` does, and activity at or
//! before it does not.
//!
//! Drives the real path the app uses: `disposition::mark_done` / `snooze`
//! write `pr_local_state`, events land in `pr_event` with `pr_derived`
//! recomputed, and `inbox_list` / `inbox_counts` set `me` and read
//! `v_inbox` in one writer transaction.

use rusqlite::{Connection, params};

use super::disposition::{mark_done, snooze};
use super::query::{InboxBucket, InboxCounts, InboxFilter, inbox_counts, inbox_list};
use super::store::recompute_derived;
use crate::db::open_in_memory;

const CREATED: &str = "2026-11-01T00:00:00Z";
const E1: &str = "2026-11-18T09:00:00Z";
/// The latest event before mark_done: the watermark.
const E2: &str = "2026-11-19T15:30:00Z";
const BEFORE_E2: &str = "2026-11-19T15:29:59Z";
const AFTER_E2: &str = "2026-11-19T15:30:01Z";
const LATER: &str = "2026-11-20T12:00:00Z";
const NOW: &str = "2026-11-20T10:00:00Z";
/// A snooze that has not expired by the real clock the view reads.
const FAR_FUTURE: &str = "2099-01-01T00:00:00Z";
const HEAD: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn add_pr(conn: &Connection, id: &str) {
    conn.execute(
        "INSERT INTO pull_request (node_id, repo_id, number, title, url, author_login, state,
             is_draft, head_sha, ci_state, created_at, remote_updated_at, summary_fetched_at)
         VALUES (?1, 1, CAST(substr(?1, 2) AS INTEGER), ?1, 'https://example.invalid/' || ?1,
             'alice', 'OPEN', 0, ?2, 'SUCCESS', ?3, ?3, ?3)",
        params![id, HEAD, CREATED],
    )
    .unwrap();
    // A review requested of me: NEEDS_ME whenever it is in the inbox.
    conn.execute(
        "INSERT INTO pr_participant (pr_id, login, role, is_team)
         VALUES (?1, 'tom', 'REVIEW_REQUESTED', 0)",
        [id],
    )
    .unwrap();
}

/// Stores an event and recomputes `pr_derived`, as a sync does.
fn event(conn: &mut Connection, pr: &str, actor: &str, at: &str) {
    let tx = conn.transaction().unwrap();
    tx.execute(
        "INSERT INTO pr_event (id, pr_id, kind, actor_login, actor_is_bot, occurred_at)
         VALUES (?1 || ':' || ?2 || ':' || ?3, ?1, 'COMMENT', ?2, 0, ?3)",
        params![pr, actor, at],
    )
    .unwrap();
    recompute_derived(&tx, &[pr.to_string()], "tom", NOW).unwrap();
    tx.commit().unwrap();
}

/// P1 and P2: alice's PRs with a review requested of me, each with alice's
/// comments at E1 and E2.
fn db() -> Connection {
    let mut conn = open_in_memory().unwrap();
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'tom');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'web', 'acme/web');",
    )
    .unwrap();
    for id in ["P1", "P2"] {
        add_pr(&conn, id);
        event(&mut conn, id, "alice", E1);
        event(&mut conn, id, "alice", E2);
    }
    conn
}

fn ids(conn: &mut Connection, me: &str, bucket: InboxBucket) -> Vec<String> {
    inbox_list(conn, me, &InboxFilter::bucket(bucket))
        .unwrap()
        .into_iter()
        .map(|i| i.node_id)
        .collect()
}

fn counts(conn: &mut Connection, me: &str) -> InboxCounts {
    inbox_counts(conn, me).unwrap()
}

fn v(xs: &[&str]) -> Vec<String> {
    xs.iter().map(|x| x.to_string()).collect()
}

/// P1 done (P2 untouched): only P2 needs me, P1 is in Done.
fn assert_p1_hidden(conn: &mut Connection, me: &str, why: &str) {
    assert_eq!(
        ids(conn, me, InboxBucket::NeedsMe),
        v(&["P2"]),
        "{why}: needs me"
    );
    assert_eq!(
        counts(conn, me),
        InboxCounts {
            needs_me: 1,
            pinned: 0,
            waiting: 0,
            done: 1,
            snoozed: 0,
        },
        "{why}: counts"
    );
}

fn assert_p1_back(conn: &mut Connection, me: &str, why: &str) {
    assert_eq!(
        ids(conn, me, InboxBucket::NeedsMe),
        v(&["P1", "P2"]),
        "{why}: needs me"
    );
    assert_eq!(
        ids(conn, me, InboxBucket::Done),
        Vec::<String>::new(),
        "{why}: done"
    );
    assert_eq!(
        counts(conn, me),
        InboxCounts {
            needs_me: 2,
            pinned: 0,
            waiting: 0,
            done: 0,
            snoozed: 0,
        },
        "{why}: counts"
    );
}

/// The fixture itself: both PRs need me before anything is done.
#[test]
fn both_prs_need_me_before_any_disposition() {
    let mut conn = db();
    assert_p1_back(&mut conn, "tom", "fresh");
}

#[test]
fn mark_done_hides_the_pr_and_sets_the_watermark() {
    let mut conn = db();
    mark_done(&mut conn, "P1", NOW).unwrap();
    assert_p1_hidden(&mut conn, "tom", "after mark_done");
    assert_eq!(ids(&mut conn, "tom", InboxBucket::Done), v(&["P1"]));
    let hu: Option<String> = conn
        .query_row(
            "SELECT handled_until FROM pr_local_state WHERE pr_id = 'P1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(hu.as_deref(), Some(E2));
}

// --- (1) my own activity never resurfaces a done PR ---

#[test]
fn my_own_events_after_done_never_resurface_it() {
    let mut conn = db();
    mark_done(&mut conn, "P1", NOW).unwrap();
    event(&mut conn, "P1", "tom", AFTER_E2);
    assert_p1_hidden(&mut conn, "tom", "my event");
    event(&mut conn, "P1", "TOM", LATER);
    assert_p1_hidden(&mut conn, "tom", "my event, upper case");
    event(&mut conn, "P1", "Tom", "2026-11-21T00:00:00Z");
    assert_p1_hidden(&mut conn, "tom", "my event, mixed case");
}

#[test]
fn my_own_events_never_resurface_it_whatever_case_me_is_stored_in() {
    let mut conn = db();
    mark_done(&mut conn, "P1", NOW).unwrap();
    event(&mut conn, "P1", "tom", LATER);
    assert_p1_hidden(&mut conn, "Tom", "me as Tom");
    assert_p1_hidden(&mut conn, "TOM", "me as TOM");
}

// --- (2) someone else's activity after handled_until resurfaces it ---

#[test]
fn someone_elses_event_after_the_watermark_resurfaces_it() {
    let mut conn = db();
    mark_done(&mut conn, "P1", NOW).unwrap();
    event(&mut conn, "P1", "bob", AFTER_E2);
    assert_p1_back(&mut conn, "tom", "bob one second after the watermark");
}

#[test]
fn someone_elses_event_resurfaces_it_even_after_my_own() {
    let mut conn = db();
    mark_done(&mut conn, "P1", NOW).unwrap();
    event(&mut conn, "P1", "tom", AFTER_E2);
    assert_p1_hidden(&mut conn, "tom", "only mine so far");
    event(&mut conn, "P1", "alice", LATER);
    assert_p1_back(&mut conn, "tom", "alice after mine");
}

// --- (3) activity at or before handled_until does not ---

#[test]
fn someone_elses_event_at_or_before_the_watermark_does_not_resurface_it() {
    let mut conn = db();
    mark_done(&mut conn, "P1", NOW).unwrap();
    event(&mut conn, "P1", "bob", E2);
    assert_p1_hidden(&mut conn, "tom", "bob exactly at the watermark");
    event(&mut conn, "P1", "carol", BEFORE_E2);
    assert_p1_hidden(&mut conn, "tom", "carol one second before");
    event(&mut conn, "P1", "dave", E1);
    assert_p1_hidden(&mut conn, "tom", "dave long before");
}

// --- SNOOZED follows the same rules ---

/// Done then snoozed into the far future: SNOOZED with the done watermark.
fn snoozed_after_done(conn: &mut Connection) {
    mark_done(conn, "P1", NOW).unwrap();
    snooze(conn, "P1", FAR_FUTURE).unwrap();
    let disp: String = conn
        .query_row(
            "SELECT disposition FROM pr_local_state WHERE pr_id = 'P1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(disp, "SNOOZED");
}

#[test]
fn snoozed_pr_stays_hidden_on_my_own_events() {
    let mut conn = db();
    snoozed_after_done(&mut conn);
    assert_eq!(ids(&mut conn, "tom", InboxBucket::NeedsMe), v(&["P2"]));
    event(&mut conn, "P1", "TOM", LATER);
    assert_eq!(ids(&mut conn, "tom", InboxBucket::NeedsMe), v(&["P2"]));
    // Snoozed is neither visible nor Done.
    assert_eq!(
        counts(&mut conn, "tom"),
        InboxCounts {
            needs_me: 1,
            pinned: 0,
            waiting: 0,
            done: 0,
            snoozed: 1,
        }
    );
}

#[test]
fn snoozed_pr_stays_hidden_on_events_at_the_watermark() {
    let mut conn = db();
    snoozed_after_done(&mut conn);
    event(&mut conn, "P1", "bob", E2);
    assert_eq!(ids(&mut conn, "tom", InboxBucket::NeedsMe), v(&["P2"]));
}

#[test]
fn snoozed_pr_resurfaces_on_someone_elses_later_event() {
    let mut conn = db();
    snoozed_after_done(&mut conn);
    event(&mut conn, "P1", "bob", AFTER_E2);
    assert_eq!(
        ids(&mut conn, "tom", InboxBucket::NeedsMe),
        v(&["P1", "P2"])
    );
}

/// A PR snoozed straight from the inbox: what already happened on it does not
/// end the snooze, the next thing someone else does ends it.
#[test]
fn snoozing_hides_a_pr_until_something_new_happens() {
    let mut conn = db();
    snooze(&mut conn, "P1", FAR_FUTURE).unwrap();
    assert_eq!(ids(&mut conn, "tom", InboxBucket::NeedsMe), v(&["P2"]));
    event(&mut conn, "P1", "bob", AFTER_E2);
    assert_eq!(
        ids(&mut conn, "tom", InboxBucket::NeedsMe),
        v(&["P1", "P2"])
    );
}

/// D5: a bot is muted by its name with or without "[bot]"; a person whose
/// login is the bare name is a different account.
#[test]
fn a_bot_is_muted_with_or_without_its_suffix() {
    for entry in ["renovate[bot]", "Renovate"] {
        let mut conn = db();
        conn.execute(
            "INSERT INTO setting (key, value) VALUES ('muted_bots', json_array(?1))",
            [entry],
        )
        .unwrap();
        mark_done(&mut conn, "P1", NOW).unwrap();
        event(&mut conn, "P1", "renovate[bot]", LATER);
        assert_p1_hidden(&mut conn, "tom", entry);
    }
    assert!(super::derive::mutes("renovate[bot]", "Renovate[bot]"));
    assert!(!super::derive::mutes("renovate[bot]", "renovate"));
    assert!(!super::derive::mutes("renovate", "renovate2[bot]"));
}
