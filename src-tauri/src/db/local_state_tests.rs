//! D1: a re-sync never alters pr_local_state; v_inbox binds `me` and mutes bots.

use super::*;

fn seed(conn: &Connection) {
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'alice');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'r', 'acme/r');
         INSERT INTO pull_request (node_id, repo_id, number, title, url, state, created_at,
             remote_updated_at, summary_fetched_at)
           VALUES ('PR1', 1, 1, 'old', 'u', 'OPEN', 't', 't', 't');
         INSERT INTO pr_derived (pr_id, my_role, bucket, reason, computed_at)
           VALUES ('PR1', 'REVIEWER', 'NEEDS_ME', 'REVIEW_REQUESTED', 't');
         INSERT INTO pr_local_state (pr_id, disposition, pinned, done_at, handled_until, note)
           VALUES ('PR1', 'DONE', 1, '2026-01-01T00:00:00Z', '2026-01-02T00:00:00Z', 'keep me');",
    )
    .unwrap();
}

/// Simulates a re-sync: remote rows are replaced wholesale.
fn resync(conn: &Connection) {
    conn.execute_batch(
        "DELETE FROM pull_request;
         INSERT INTO pull_request (node_id, repo_id, number, title, url, state, created_at,
             remote_updated_at, summary_fetched_at)
           VALUES ('PR1', 1, 1, 'new title', 'u', 'OPEN', 't', 't2', 't2');",
    )
    .unwrap();
}

type LocalRow = (String, i64, Option<String>, Option<String>, Option<String>);

fn local_row(conn: &Connection) -> LocalRow {
    conn.query_row(
        "SELECT disposition, pinned, done_at, handled_until, note FROM pr_local_state",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )
    .unwrap()
}

#[test]
fn resync_leaves_local_state_untouched() {
    let conn = open_in_memory().unwrap();
    seed(&conn);
    let before = local_row(&conn);
    resync(&conn);
    resync(&conn);
    assert_eq!(local_row(&conn), before);
    let title: String = conn
        .query_row("SELECT title FROM pull_request", [], |r| r.get(0))
        .unwrap();
    assert_eq!(title, "new title");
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

struct Case {
    name: &'static str,
    actor: &'static str,
    is_bot: i64,
    muted: &'static str,
    me: &'static str,
    visible: bool,
}

#[test]
fn done_pr_resurfaces_by_me_and_muted_bots_table() {
    let cases = [
        Case {
            name: "other human resurfaces",
            actor: "bob",
            is_bot: 0,
            muted: "[]",
            me: "alice",
            visible: true,
        },
        Case {
            name: "my own activity does not",
            actor: "alice",
            is_bot: 0,
            muted: "[]",
            me: "alice",
            visible: false,
        },
        Case {
            name: "same actor resurfaces when me differs",
            actor: "alice",
            is_bot: 0,
            muted: "[]",
            me: "bob",
            visible: true,
        },
        Case {
            name: "unmuted bot resurfaces",
            actor: "ci-bot",
            is_bot: 1,
            muted: "[]",
            me: "alice",
            visible: true,
        },
        Case {
            name: "muted bot excluded",
            actor: "ci-bot",
            is_bot: 1,
            muted: "[\"ci-bot\"]",
            me: "alice",
            visible: false,
        },
        Case {
            name: "other bot still resurfaces",
            actor: "dep-bot",
            is_bot: 1,
            muted: "[\"ci-bot\"]",
            me: "alice",
            visible: true,
        },
    ];
    for c in cases {
        let mut conn = open_in_memory().unwrap();
        seed(&conn);
        set_muted(&conn, c.muted);
        add_event(&conn, "E1", c.actor, c.is_bot);
        let ids = inbox_ids_on_writer(&mut conn, c.me).unwrap();
        assert_eq!(ids.contains(&"PR1".to_string()), c.visible, "{}", c.name);
    }
}

#[test]
fn me_is_rebound_per_call() {
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    add_event(&conn, "E1", "bob", 0);
    assert_eq!(inbox_ids_on_writer(&mut conn, "alice").unwrap().len(), 1);
    assert!(inbox_ids_on_writer(&mut conn, "bob").unwrap().is_empty());
}

#[test]
fn no_me_row_means_nothing_resurfaces() {
    let conn = open_in_memory().unwrap();
    seed(&conn);
    add_event(&conn, "E1", "bob", 0);
    let n: i64 = conn
        .query_row("SELECT count(*) FROM v_inbox", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
}

#[test]
fn empty_me_is_refused() {
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    for me in ["", "  "] {
        assert!(matches!(
            inbox_ids_on_writer(&mut conn, me),
            Err(DbError::MissingMe)
        ));
    }
}

fn temp_db(tag: &str) -> (Db, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("octoloco-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("t.db")).unwrap();
    (db, dir)
}

/// PR1 resurfaces for alice (bob commented); PR2 resurfaces for bob (alice commented).
fn seed_two(conn: &Connection) {
    seed(conn);
    conn.execute_batch(
        "INSERT INTO pull_request (node_id, repo_id, number, title, url, state, created_at,
             remote_updated_at, summary_fetched_at)
           VALUES ('PR2', 1, 2, 't2', 'u', 'OPEN', 't', 't', 't');
         INSERT INTO pr_derived (pr_id, my_role, bucket, reason, computed_at)
           VALUES ('PR2', 'REVIEWER', 'NEEDS_ME', 'REVIEW_REQUESTED', 't');
         INSERT INTO pr_local_state (pr_id, disposition, handled_until)
           VALUES ('PR2', 'DONE', '2026-01-02T00:00:00Z');
         INSERT INTO pr_event (id, pr_id, kind, actor_login, occurred_at)
           VALUES ('E2', 'PR2', 'COMMENT', 'alice', '2026-02-01T00:00:00Z');",
    )
    .unwrap();
    add_event(conn, "E1", "bob", 0);
}

#[test]
fn writing_me_on_a_reader_fails_and_leaves_me_unchanged() {
    let (db, dir) = temp_db("ro");
    db.write(|c| {
        seed_two(c);
        set_me(c, "carol")
    })
    .unwrap();
    let r = db.read(|c| set_me(c, "mallory"));
    assert!(r.is_err(), "reader accepted a write");
    let me: String = db
        .read(|c| Ok(c.query_row("SELECT login FROM me", [], |r| r.get(0))?))
        .unwrap();
    assert_eq!(me, "carol");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn inbox_ids_works_while_a_reader_is_open() {
    let (db, dir) = temp_db("open");
    db.write(|c| {
        seed_two(c);
        Ok(())
    })
    .unwrap();
    db.read(|_reader| {
        assert_eq!(db.inbox_ids("alice").unwrap(), vec!["PR1".to_string()]);
        assert_eq!(db.inbox_ids("bob").unwrap(), vec!["PR2".to_string()]);
        Ok(())
    })
    .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn concurrent_callers_each_get_their_own_me() {
    let (db, dir) = temp_db("race");
    db.write(|c| {
        seed_two(c);
        Ok(())
    })
    .unwrap();
    let db = std::sync::Arc::new(db);
    let handles: Vec<_> = [("alice", "PR1"), ("bob", "PR2")]
        .into_iter()
        .map(|(me, want)| {
            let db = std::sync::Arc::clone(&db);
            std::thread::spawn(move || {
                for _ in 0..200 {
                    assert_eq!(db.inbox_ids(me).unwrap(), vec![want.to_string()], "{me}");
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn migration_comment_no_longer_claims_schema_sql() {
    let src = include_str!("mod.rs");
    assert!(!src.contains("minus its PRAGMAs"));
}
