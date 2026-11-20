//! I8 (#83): a PR open with no activity for `stale_days` is flagged stale.
//! Checked on sample PRs and events through `derive`, and through
//! `recompute_derived` into the stored `pr_derived.is_stale` column.

use rusqlite::Connection;

use super::derive::{Event, Me, Pr, Review, Thread, ThreadComment, derive};
use super::store::recompute_derived;
use crate::db::open_in_memory;

const CREATED: &str = "2026-11-01T00:00:00Z";
const NOW: &str = "2026-11-20T12:00:00Z";
const HEAD: &str = "cccccccccccccccccccccccccccccccccccccccc";

fn me(stale_days: u32) -> Me {
    Me {
        login: "tom".into(),
        teams: Vec::new(),
        muted_bots: vec!["renovate[bot]".into()],
        stale_days,
    }
}

fn pr(state: &str, updated: &str) -> Pr {
    Pr {
        author_login: Some("tom".into()),
        state: state.into(),
        is_draft: false,
        head_sha: Some(HEAD.into()),
        review_decision: None,
        mergeable: Some("MERGEABLE".into()),
        merge_state_status: None,
        ci_state: Some("SUCCESS".into()),
        created_at: CREATED.into(),
        remote_updated_at: updated.into(),
    }
}

fn event(actor: &str, at: &str) -> Event {
    Event {
        kind: "COMMENT".into(),
        actor_login: Some(actor.into()),
        actor_is_bot: actor.ends_with("[bot]"),
        occurred_at: at.into(),
    }
}

fn review(author: &str, at: &str) -> Review {
    Review {
        author_login: Some(author.into()),
        state: "COMMENTED".into(),
        commit_sha: Some(HEAD.into()),
        submitted_at: Some(at.into()),
    }
}

fn thread(author: &str, at: &str) -> Thread {
    Thread {
        root_author_login: Some(author.into()),
        is_resolved: false,
        comments: vec![ThreadComment {
            author_login: Some(author.into()),
            created_at: at.into(),
        }],
    }
}

/// One sample PR: its inputs and the stale flag derive must give.
struct Sample {
    name: &'static str,
    pr: Pr,
    reviews: Vec<Review>,
    threads: Vec<Thread>,
    events: Vec<Event>,
}

impl Sample {
    fn new(name: &'static str, pr: Pr) -> Self {
        Sample {
            name,
            pr,
            reviews: Vec::new(),
            threads: Vec::new(),
            events: Vec::new(),
        }
    }
    fn stale(&self, me: &Me, now: &str) -> bool {
        derive(
            &self.pr,
            &[],
            &self.reviews,
            &self.threads,
            &[],
            &self.events,
            me,
            now,
        )
        .is_stale
    }
}

// --- I8 clause 1 (#83): an open PR whose last activity is older than stale_days is stale ---

#[test]
fn i8_c1_open_pr_idle_past_stale_days_is_stale() {
    let mut samples = vec![
        Sample::new(
            "no detail, updatedAt 10 days ago",
            pr("OPEN", "2026-11-10T12:00:00Z"),
        ),
        Sample::new("no detail, created 19.5 days ago", pr("OPEN", CREATED)),
    ];
    let mut s = Sample::new("last event 8 days ago", pr("OPEN", NOW));
    s.events = vec![
        event("alice", "2026-11-05T00:00:00Z"),
        event("bob", "2026-11-12T12:00:00Z"),
    ];
    samples.push(s);
    let mut s = Sample::new("last review 9 days ago", pr("OPEN", NOW));
    s.reviews = vec![review("alice", "2026-11-11T12:00:00Z")];
    samples.push(s);
    let mut s = Sample::new("last thread comment exactly 7 days ago", pr("OPEN", NOW));
    s.threads = vec![thread("alice", "2026-11-13T12:00:00Z")];
    samples.push(s);
    // A muted bot's newer activity is not activity.
    let mut s = Sample::new("only a muted bot since", pr("OPEN", NOW));
    s.events = vec![
        event("alice", "2026-11-10T00:00:00Z"),
        event("renovate[bot]", "2026-11-20T11:00:00Z"),
    ];
    samples.push(s);
    for s in &samples {
        assert!(s.stale(&me(7), NOW), "{}", s.name);
    }
}

// --- I8 clause 2 (#83): a PR with activity within stale_days is not stale ---

#[test]
fn i8_c2_activity_within_stale_days_is_not_stale() {
    let mut samples = vec![Sample::new(
        "no detail, updatedAt 2 days ago",
        pr("OPEN", "2026-11-18T12:00:00Z"),
    )];
    let mut s = Sample::new("event one second short of 7 days", pr("OPEN", CREATED));
    s.events = vec![event("alice", "2026-11-13T12:00:01Z")];
    samples.push(s);
    let mut s = Sample::new("review yesterday", pr("OPEN", CREATED));
    s.reviews = vec![review("alice", "2026-11-19T12:00:00Z")];
    samples.push(s);
    let mut s = Sample::new("thread reply 3 days ago", pr("OPEN", CREATED));
    s.threads = vec![thread("bob", "2026-11-17T12:00:00Z")];
    samples.push(s);
    // An unmuted bot counts as activity.
    let mut s = Sample::new("unmuted bot today", pr("OPEN", CREATED));
    s.events = vec![event("dependabot[bot]", "2026-11-20T09:00:00Z")];
    samples.push(s);
    // My own recent activity counts too.
    let mut s = Sample::new("my own comment today", pr("OPEN", CREATED));
    s.events = vec![event("tom", "2026-11-20T10:00:00Z")];
    samples.push(s);
    // Closed and merged PRs are never stale, however old.
    samples.push(Sample::new("closed, idle 19 days", pr("CLOSED", CREATED)));
    samples.push(Sample::new("merged, idle 19 days", pr("MERGED", CREATED)));
    for s in &samples {
        assert!(!s.stale(&me(7), NOW), "{}", s.name);
    }
}

// --- I8 clause 3 (#83): stale_days 0 disables the flag ---

#[test]
fn i8_c3_stale_days_zero_disables_the_flag() {
    let mut idle = Sample::new("idle 19 days", pr("OPEN", CREATED));
    idle.events = vec![event("alice", CREATED)];
    // Stale at any positive setting below its idle time...
    for days in [1, 7, 19] {
        assert!(idle.stale(&me(days), NOW), "stale_days {days}");
    }
    assert!(!idle.stale(&me(20), NOW), "stale_days 20");
    // ...and never at 0, even years later.
    for now in [NOW, "2030-01-01T00:00:00Z"] {
        assert!(!idle.stale(&me(0), now), "{now}");
    }
}

// --- I8 clause 4 (#83): recompute stores is_stale = 1 or 0 in pr_derived from the stale_days setting ---

/// My open PR `id`, created and last updated at `at`, with green CI.
fn add_pr(conn: &Connection, id: &str, at: &str) {
    conn.execute(
        "INSERT INTO pull_request (node_id, repo_id, number, title, url, author_login, state,
             is_draft, head_sha, ci_state, created_at, remote_updated_at, summary_fetched_at)
         VALUES (?1, 1, CAST(substr(?1, 2) AS INTEGER), ?1, 'https://example.invalid/' || ?1,
             'tom', 'OPEN', 0, ?2, 'SUCCESS', ?3, ?3, ?3)",
        rusqlite::params![id, HEAD, at],
    )
    .unwrap();
}

fn add_event(conn: &Connection, pr: &str, actor: &str, at: &str) {
    conn.execute(
        "INSERT INTO pr_event (id, pr_id, kind, actor_login, actor_is_bot, occurred_at)
         VALUES (?1 || ':' || ?3, ?1, 'COMMENT', ?2, 0, ?3)",
        rusqlite::params![pr, actor, at],
    )
    .unwrap();
}

/// P1: created 19 days ago, no events. P2: created 19 days ago, an event
/// 8 days ago. P3: created 19 days ago, an event yesterday.
fn sample_db() -> Connection {
    let conn = open_in_memory().unwrap();
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'tom');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'web', 'acme/web');",
    )
    .unwrap();
    for id in ["P1", "P2", "P3"] {
        add_pr(&conn, id, CREATED);
    }
    add_event(&conn, "P2", "alice", "2026-11-12T12:00:00Z");
    add_event(&conn, "P3", "alice", "2026-11-19T12:00:00Z");
    conn
}

/// Recompute P1..P3 and read back each stored `is_stale`.
fn stored(conn: &mut Connection) -> Vec<(String, i64)> {
    let ids: Vec<String> = ["P1", "P2", "P3"].map(String::from).to_vec();
    let tx = conn.transaction().unwrap();
    assert_eq!(recompute_derived(&tx, &ids, "tom", NOW).unwrap(), 3);
    tx.commit().unwrap();
    conn.prepare("SELECT pr_id, is_stale FROM pr_derived ORDER BY pr_id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn set_stale_days(conn: &Connection, v: &str) {
    conn.execute(
        "INSERT INTO setting (key, value) VALUES ('stale_days', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [v],
    )
    .unwrap();
}

fn rows(v: [i64; 3]) -> Vec<(String, i64)> {
    ["P1", "P2", "P3"]
        .into_iter()
        .zip(v)
        .map(|(id, s)| (id.to_string(), s))
        .collect()
}

#[test]
fn i8_c4_recompute_stores_is_stale_from_the_setting() {
    let mut conn = sample_db();
    // Default 7 days: P1 (19 days idle) and P2 (8 days) are stale, P3 not.
    assert_eq!(stored(&mut conn), rows([1, 1, 0]));
    set_stale_days(&conn, "10");
    assert_eq!(stored(&mut conn), rows([1, 0, 0]));
    set_stale_days(&conn, "1");
    assert_eq!(stored(&mut conn), rows([1, 1, 1]));
    // 0 disables the flag: every stored row reads 0.
    set_stale_days(&conn, "0");
    assert_eq!(stored(&mut conn), rows([0, 0, 0]));
}
