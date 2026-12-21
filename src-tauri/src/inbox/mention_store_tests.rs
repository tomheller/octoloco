//! I16: mentions of me or my teams in other people's comments put the PR in
//! Needs me until I answer; the recompute reads them from `comment.mentions`.

use rusqlite::{Connection, params};

use super::store::recompute_derived;
use crate::db::open_in_memory;

const NOW: &str = "2026-11-20T10:00:00Z";
const T1: &str = "2026-11-18T09:00:00Z";
const T2: &str = "2026-11-19T09:00:00Z";

fn db() -> Connection {
    let conn = open_in_memory().unwrap();
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'tom');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'web', 'acme/web');
         INSERT INTO my_team (account_login, org_login, team_slug, refreshed_at)
           VALUES ('tom', 'acme', 'core', 'x');
         INSERT INTO pull_request (node_id, repo_id, number, title, url, author_login, state,
             is_draft, created_at, remote_updated_at, summary_fetched_at)
           VALUES ('P1', 1, 1, 't', 'u', 'alice', 'OPEN', 0, '2026-11-01T00:00:00Z', 'x', 'x');",
    )
    .unwrap();
    conn
}

fn comment(conn: &Connection, id: &str, by: &str, mentions: Option<&str>, at: &str) {
    conn.execute(
        "INSERT INTO comment (id, pr_id, author_login, body_preview, created_at, mentions)
         VALUES (?1, 'P1', ?2, 'b', ?3, ?4)",
        params![id, by, at, mentions],
    )
    .unwrap();
}

fn reason(conn: &Connection) -> (String, String) {
    recompute_derived(conn, &["P1".to_string()], "tom", NOW).unwrap();
    conn.query_row(
        "SELECT bucket, reason FROM pr_derived WHERE pr_id = 'P1'",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .unwrap()
}

#[test]
fn no_mention_stays_waiting() {
    let conn = db();
    comment(&conn, "c1", "bob", None, T1);
    assert_eq!(
        reason(&conn),
        ("WAITING".into(), "AWAITING_REVIEWERS".into())
    );
}

#[test]
fn a_mention_of_me_needs_me() {
    let conn = db();
    comment(&conn, "c1", "bob", Some("tom"), T1);
    assert_eq!(reason(&conn), ("NEEDS_ME".into(), "MENTIONED".into()));
}

#[test]
fn a_mention_of_my_team_needs_me_but_another_team_does_not() {
    let conn = db();
    comment(&conn, "c1", "bob", Some("acme/other"), T1);
    assert_eq!(reason(&conn).0, "WAITING");
    comment(&conn, "c2", "bob", Some("acme/core"), T1);
    assert_eq!(reason(&conn), ("NEEDS_ME".into(), "MENTIONED".into()));
}

#[test]
fn my_own_comment_never_mentions_me_and_my_reply_answers_a_mention() {
    let conn = db();
    comment(&conn, "c1", "tom", Some("tom"), T1);
    assert_eq!(reason(&conn).0, "WAITING");
    comment(&conn, "c2", "bob", Some("tom"), T2);
    assert_eq!(reason(&conn).0, "NEEDS_ME");
    comment(&conn, "c3", "tom", None, "2026-11-19T10:00:00Z");
    assert_eq!(reason(&conn).0, "WAITING", "I replied after the mention");
    comment(&conn, "c4", "carol", Some("tom"), "2026-11-19T12:00:00Z");
    assert_eq!(reason(&conn).0, "NEEDS_ME", "a newer mention asks again");
}

#[test]
fn a_review_of_mine_answers_a_mention_too() {
    let conn = db();
    comment(&conn, "c1", "bob", Some("tom"), T1);
    conn.execute(
        "INSERT INTO review (id, pr_id, author_login, state, commit_sha, submitted_at)
         VALUES ('r1', 'P1', 'tom', 'COMMENTED', 'abc', ?1)",
        [T2],
    )
    .unwrap();
    assert_eq!(reason(&conn).0, "WAITING");
}

#[test]
fn a_muted_bot_cannot_mention_me() {
    let conn = db();
    conn.execute(
        "INSERT INTO setting (key, value) VALUES ('muted_bots', '[\"dependabot[bot]\"]')
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [],
    )
    .unwrap();
    comment(&conn, "c1", "dependabot[bot]", Some("tom"), T1);
    assert_eq!(reason(&conn).0, "WAITING");
}

#[test]
fn storing_a_comment_records_the_handles_of_its_full_body() {
    use crate::db::detail::body_preview;
    // A mention far past the stored preview is still found.
    let body = format!("{} cc @Tom and @acme/Core", "x ".repeat(300));
    assert!(!body_preview(&body).contains("@Tom"));
    assert_eq!(
        crate::inbox::mention::joined(&body).as_deref(),
        Some("tom acme/core")
    );
}
