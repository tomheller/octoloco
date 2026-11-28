//! D2: migrations apply idempotently on fresh and existing databases.

use super::*;

fn table_count(conn: &Connection) -> i64 {
    conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type IN ('table','view')",
        [],
        |r| r.get(0),
    )
    .unwrap()
}

fn version(conn: &Connection) -> i64 {
    conn.pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap()
}

#[test]
fn fresh_db_gets_full_schema() {
    let conn = open_in_memory().unwrap();
    for name in [
        "pull_request",
        "pr_local_state",
        "pr_event",
        "setting",
        "me",
        "v_inbox",
        "worktree",
    ] {
        let n: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name = ?1",
                [name],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1, "missing {name}");
    }
    assert!(version(&conn) >= 1);
}

#[test]
fn rerunning_migrations_is_a_no_op() {
    let mut conn = open_in_memory().unwrap();
    let (tables, v) = (table_count(&conn), version(&conn));
    for _ in 0..3 {
        migrate(&mut conn).unwrap();
    }
    assert_eq!((table_count(&conn), version(&conn)), (tables, v));
}

#[test]
fn existing_file_db_keeps_data_across_reopen() {
    let dir = std::env::temp_dir().join(format!("octoloco-mig-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("t.db");
    let _ = std::fs::remove_file(&path);
    {
        let db = Db::open(&path).unwrap();
        db.write(|c| {
            c.execute("INSERT INTO setting (key, value) VALUES ('k', '1')", [])?;
            Ok(())
        })
        .unwrap();
    }
    let db = Db::open(&path).unwrap();
    let v: String = db
        .read(|c| Ok(c.query_row("SELECT value FROM setting WHERE key='k'", [], |r| r.get(0))?))
        .unwrap();
    assert_eq!(v, "1");
    let mode: String = db
        .read(|c| Ok(c.pragma_query_value(None, "journal_mode", |r| r.get(0))?))
        .unwrap();
    assert_eq!(mode, "wal");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn foreign_keys_are_enforced() {
    let conn = open_in_memory().unwrap();
    let r = conn.execute("INSERT INTO org (account_id, login) VALUES (999, 'x')", []);
    assert!(r.is_err());
}

#[test]
fn latest_version_covers_all_migrations() {
    let conn = open_in_memory().unwrap();
    assert_eq!(version(&conn), 11);
}

#[test]
fn participant_migration_keeps_valid_rows_and_drops_mixed_ones() {
    let mut conn = Connection::open_in_memory().unwrap();
    configure(&conn).unwrap();
    migrations().to_version(&mut conn, 2).unwrap();
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'a');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'r', 'acme/r');
         INSERT INTO pull_request (node_id, repo_id, number, title, url, state, created_at,
             remote_updated_at, summary_fetched_at)
           VALUES ('PR1', 1, 1, 't', 'u', 'OPEN', 't', 't', 't');
         INSERT INTO pr_participant (pr_id, login, role, is_team) VALUES
           ('PR1', 'bob', 'AUTHOR', 0),
           ('PR1', 'acme/core', 'REVIEW_REQUESTED', 1),
           ('PR1', 'acme/web', 'REVIEW_REQUESTED', 0),
           ('PR1', 'solo', 'REVIEW_REQUESTED', 1);",
    )
    .unwrap();
    migrate(&mut conn).unwrap();
    let rows: Vec<(String, i64)> = conn
        .prepare("SELECT login, is_team FROM pr_participant ORDER BY login")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(rows, vec![("acme/core".into(), 1), ("bob".into(), 0)]);
    let idx: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE name = 'idx_participant_login'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(idx, 1);
    // The cascade from pull_request still holds after the rebuild.
    conn.execute("DELETE FROM pull_request", []).unwrap();
    let n: i64 = conn
        .query_row("SELECT count(*) FROM pr_participant", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
}

// --- S7 clause 2 (#23): migration 0004 keeps rows and folds case variants into one ---

#[test]
fn s7_c2_login_nocase_migration_keeps_rows_and_merges_case_variants() {
    let mut conn = Connection::open_in_memory().unwrap();
    configure(&conn).unwrap();
    migrations().to_version(&mut conn, 3).unwrap();
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'a');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'r', 'acme/r');
         INSERT INTO pull_request (node_id, repo_id, number, title, url, state, created_at,
             remote_updated_at, summary_fetched_at)
           VALUES ('PR1', 1, 1, 't', 'u', 'OPEN', 't', 't', 't');
         INSERT INTO pr_participant (pr_id, login, role, is_team) VALUES
           ('PR1', 'Bob', 'AUTHOR', 0),
           ('PR1', 'bob', 'AUTHOR', 0),
           ('PR1', 'bob', 'REVIEWER', 0),
           ('PR1', 'dependabot[bot]', 'MENTIONED', 0),
           ('PR1', 'ACME/Core', 'REVIEW_REQUESTED', 1),
           ('PR1', 'bo' || char(0) || 'b', 'ASSIGNEE', 0);",
    )
    .unwrap();
    migrate(&mut conn).unwrap();
    let rows: Vec<(String, String)> = conn
        .prepare("SELECT login, role FROM pr_participant ORDER BY login, role")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let s = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(
        rows,
        vec![
            s("acme/core", "REVIEW_REQUESTED"),
            s("bob", "AUTHOR"),
            s("bob", "REVIEWER"),
            s("dependabot[bot]", "MENTIONED"),
        ]
    );
    let idx: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE name = 'idx_participant_login'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(idx, 1);
    conn.execute("DELETE FROM pull_request", []).unwrap();
    let n: i64 = conn
        .query_row("SELECT count(*) FROM pr_participant", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
}
