//! D5 / S7 (#28): v_inbox compares `me`, authors, participants and muted
//! bots case-insensitively; the schema refuses BLOB and over-long logins.

use super::*;

/// One open PR, marked DONE with a watermark, so only new activity by
/// someone other than `me` (and not a muted bot) brings it back.
fn seed(conn: &Connection) {
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'tom');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'r', 'acme/r');
         INSERT INTO pull_request (node_id, repo_id, number, title, url, author_login, state,
             created_at, remote_updated_at, summary_fetched_at)
           VALUES ('PR1', 1, 1, 't', 'u', 'TOM', 'OPEN', 't', 't', 't');
         INSERT INTO pr_derived (pr_id, my_role, bucket, reason, computed_at)
           VALUES ('PR1', 'AUTHOR', 'NEEDS_ME', 'CI_FAILING', 't');
         INSERT INTO pr_local_state (pr_id, disposition, handled_until)
           VALUES ('PR1', 'DONE', '2026-01-02T00:00:00Z');",
    )
    .unwrap();
}

fn add_event(conn: &Connection, id: &str, actor: &str, is_bot: i64) {
    conn.execute(
        "INSERT INTO pr_event (id, pr_id, kind, actor_login, actor_is_bot, occurred_at)
         VALUES (?1, 'PR1', 'COMMENT', ?2, ?3, '2026-02-01T00:00:00Z')",
        rusqlite::params![id, actor, is_bot],
    )
    .unwrap();
}

fn set_muted(conn: &Connection, json: &str) {
    conn.execute(
        "INSERT INTO setting (key, value) VALUES ('muted_bots', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [json],
    )
    .unwrap();
}

fn visible(conn: &mut Connection, me: &str) -> bool {
    inbox_ids_on_writer(conn, me)
        .unwrap()
        .contains(&"PR1".to_string())
}

fn insert_participant(conn: &Connection, login: &str, role: &str, is_team: i64) -> bool {
    conn.execute(
        "INSERT INTO pr_participant (pr_id, login, role, is_team) VALUES ('PR1', ?1, ?2, ?3)",
        rusqlite::params![login, role, is_team],
    )
    .is_ok()
}

// --- S7 clause 1 (#28): a muted bot is muted whatever the case of its login ---

#[test]
fn s7_c1_muted_bot_matches_any_case() {
    // (actor on the event, muted_bots entry, should resurface)
    let cases = [
        ("Dependabot[bot]", "[\"dependabot[bot]\"]", false),
        ("dependabot[bot]", "[\"Dependabot[bot]\"]", false),
        ("DEPENDABOT[BOT]", "[\"dependabot[bot]\"]", false),
        ("dependabot[bot]", "[\"dependabot[bot]\"]", false),
        // An unmuted bot, any case, still resurfaces.
        ("Renovate[bot]", "[\"dependabot[bot]\"]", true),
        ("renovate[bot]", "[]", true),
    ];
    for (actor, muted, want) in cases {
        let mut conn = open_in_memory().unwrap();
        seed(&conn);
        set_muted(&conn, muted);
        add_event(&conn, "E1", actor, 1);
        assert_eq!(
            visible(&mut conn, "tom"),
            want,
            "actor {actor} muted {muted}"
        );
    }
}

#[test]
fn s7_c1_muted_bot_mixed_case_only_mutes_that_bot() {
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    set_muted(&conn, "[\"Dependabot[bot]\"]");
    add_event(&conn, "E1", "dependabot[bot]", 1);
    assert!(!visible(&mut conn, "tom"));
    add_event(&conn, "E2", "Alice", 0);
    assert!(visible(&mut conn, "tom"));
}

// --- S7 clause 2 (#28): me matches participant and author logins case-insensitively ---

#[test]
fn s7_c2_own_activity_in_any_case_does_not_resurface() {
    for (actor, me) in [("Tom", "tom"), ("tom", "Tom"), ("TOM", "tOm")] {
        let mut conn = open_in_memory().unwrap();
        seed(&conn);
        add_event(&conn, "E1", actor, 0);
        assert!(!visible(&mut conn, me), "actor {actor} is me {me}");
    }
    // Someone else still brings it back.
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    add_event(&conn, "E1", "Tomas", 0);
    assert!(visible(&mut conn, "tom"));
}

fn me_flags(conn: &mut Connection, me: &str) -> (i64, i64) {
    let tx = conn.transaction().unwrap();
    set_me(&tx, me).unwrap();
    let flags = tx
        .query_row(
            "SELECT me_is_author, me_is_participant FROM v_inbox WHERE node_id = 'PR1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    tx.commit().unwrap();
    flags
}

#[test]
fn s7_c2_me_matches_author_and_participant_any_case() {
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    // INBOX so the row is listed regardless of activity.
    conn.execute("UPDATE pr_local_state SET disposition = 'INBOX'", [])
        .unwrap();
    // author_login keeps display case ("TOM"); the participant is stored folded.
    assert!(insert_participant(&conn, "tom", "AUTHOR", 0));
    assert_eq!(me_flags(&mut conn, "Tom"), (1, 1));
    assert_eq!(me_flags(&mut conn, "tom"), (1, 1));
    assert_eq!(me_flags(&mut conn, "TOM"), (1, 1));
    assert_eq!(me_flags(&mut conn, "tomas"), (0, 0));
    // Participant only (someone else authored it): still me, any case.
    conn.execute_batch(
        "DELETE FROM pr_participant;
         UPDATE pull_request SET author_login = 'Alice';",
    )
    .unwrap();
    assert!(insert_participant(&conn, "tom", "REVIEWER", 0));
    assert_eq!(me_flags(&mut conn, "tOM"), (0, 1));
    assert_eq!(me_flags(&mut conn, "ALICE"), (1, 0));
    // A NULL author is not me.
    conn.execute("UPDATE pull_request SET author_login = NULL", [])
        .unwrap();
    assert_eq!(me_flags(&mut conn, "tom"), (0, 1));
}

// --- S7 clause 3 (#28): BLOB and over-long logins are refused by the schema ---

#[test]
fn s7_c3_blob_login_is_refused() {
    let conn = open_in_memory().unwrap();
    seed(&conn);
    let blobs: [&[u8]; 4] = [b"bob", b"BOB", b"bo\0b", b"bo\x07b"];
    for b in blobs {
        let ok = conn
            .execute(
                "INSERT INTO pr_participant (pr_id, login, role, is_team)
                 VALUES ('PR1', ?1, 'AUTHOR', 0)",
                rusqlite::params![b],
            )
            .is_ok();
        assert!(!ok, "blob login {b:?} was stored");
    }
    // Raw SQL blob literals are refused too.
    assert!(
        conn.execute(
            "INSERT INTO pr_participant (pr_id, login, role, is_team)
             VALUES ('PR1', X'626F62', 'AUTHOR', 0)",
            [],
        )
        .is_err()
    );
    let n: i64 = conn
        .query_row("SELECT count(*) FROM pr_participant", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
    // The same login as text is fine.
    assert!(insert_participant(&conn, "bob", "AUTHOR", 0));
}

#[test]
fn s7_c3_over_long_login_is_refused() {
    let conn = open_in_memory().unwrap();
    seed(&conn);
    let user39 = "a".repeat(39);
    let bot44 = format!("{}[bot]", "a".repeat(39));
    let team140 = format!("{}/{}", "o".repeat(39), "s".repeat(100));
    assert!(insert_participant(&conn, &user39, "AUTHOR", 0));
    assert!(insert_participant(&conn, &bot44, "MENTIONED", 0));
    assert!(insert_participant(&conn, &team140, "REVIEW_REQUESTED", 1));
    // One past each cap is refused.
    assert!(!insert_participant(&conn, &"a".repeat(45), "REVIEWER", 0));
    assert!(!insert_participant(
        &conn,
        &format!("{}[bot]", "a".repeat(40)),
        "REVIEWER",
        0
    ));
    let team141 = format!("{}/{}", "o".repeat(39), "s".repeat(101));
    assert!(!insert_participant(&conn, &team141, "REVIEW_REQUESTED", 1));
    assert!(!insert_participant(
        &conn,
        &"a".repeat(10_000),
        "REVIEWER",
        0
    ));
}

#[test]
fn s7_c3_migration_keeps_valid_rows_and_drops_blob_and_over_long() {
    let mut conn = Connection::open_in_memory().unwrap();
    configure(&conn).unwrap();
    migrations().to_version(&mut conn, 4).unwrap();
    seed(&conn);
    let long_user = "a".repeat(60);
    conn.execute_batch(&format!(
        "INSERT INTO pr_participant (pr_id, login, role, is_team) VALUES
           ('PR1', 'bob', 'AUTHOR', 0),
           ('PR1', 'bob', 'REVIEWER', 0),
           ('PR1', 'dependabot[bot]', 'MENTIONED', 0),
           ('PR1', 'acme/core', 'REVIEW_REQUESTED', 1),
           ('PR1', X'636172', 'ASSIGNEE', 0),
           ('PR1', '{long_user}', 'MENTIONED', 0);"
    ))
    .unwrap();
    // 0004 let the blob and the long login in.
    let before: i64 = conn
        .query_row("SELECT count(*) FROM pr_participant", [], |r| r.get(0))
        .unwrap();
    assert_eq!(before, 6);
    migrate(&mut conn).unwrap();
    let rows: Vec<(String, String, i64)> = conn
        .prepare("SELECT login, role, is_team FROM pr_participant ORDER BY login, role")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let s = |a: &str, b: &str, t: i64| (a.to_string(), b.to_string(), t);
    assert_eq!(
        rows,
        vec![
            s("acme/core", "REVIEW_REQUESTED", 1),
            s("bob", "AUTHOR", 0),
            s("bob", "REVIEWER", 0),
            s("dependabot[bot]", "MENTIONED", 0),
        ]
    );
    // Index and cascade survive the rebuild; the NOCASE key still folds case.
    let idx: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE name = 'idx_participant_login'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(idx, 1);
    assert!(conn
        .execute(
            "INSERT INTO pr_participant (pr_id, login, role, is_team) VALUES ('PR1', 'BOB', 'AUTHOR', 0)",
            [],
        )
        .is_err());
    conn.execute("DELETE FROM pull_request", []).unwrap();
    let n: i64 = conn
        .query_row("SELECT count(*) FROM pr_participant", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
}
