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
    assert_eq!(version(&conn), 25);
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

// ---- updates: backup before migrating, refuse a newer database ----

mod upgrade {
    use super::*;
    use rusqlite_migration::{M, Migrations};

    fn tmp(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("octoloco-mig-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("octoloco.db")
    }

    /// A database as an older release left it: only the first `n` migrations.
    fn at_schema(path: &std::path::Path, n: usize) {
        let mut conn = Connection::open(path).unwrap();
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        let steps: Vec<M<'static>> = super::super::migration_steps()
            .into_iter()
            .take(n)
            .collect();
        Migrations::new(steps).to_latest(&mut conn).unwrap();
        assert_eq!(version(&conn), n as i64);
    }

    fn objects(conn: &Connection) -> Vec<String> {
        let mut st = conn
            .prepare("SELECT type || ':' || name FROM sqlite_master WHERE name NOT LIKE 'sqlite_%' ORDER BY 1")
            .unwrap();
        st.query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
    }

    fn backups(path: &std::path::Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .flatten()
            .filter_map(|e| e.file_name().to_str().map(str::to_owned))
            .filter(|n| n.contains(".bak-schema-"))
            .collect();
        v.sort();
        v
    }

    #[test]
    fn every_released_schema_migrates_to_the_same_shape_as_a_fresh_one() {
        let fresh = objects(&open_in_memory().unwrap());
        for n in 1..schema_version() {
            let path = tmp(&format!("from{n}"));
            at_schema(&path, n);
            let db = Db::open(&path).unwrap();
            db.read(|c| {
                assert_eq!(version(c) as usize, schema_version(), "from schema {n}");
                assert_eq!(objects(c), fresh, "from schema {n}");
                let ok: String = c.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
                assert_eq!(ok, "ok");
                let bad = c
                    .prepare("PRAGMA foreign_key_check")?
                    .query_map([], |_| Ok(()))?
                    .count();
                assert_eq!(bad, 0, "from schema {n}");
                Ok(())
            })
            .unwrap();
        }
    }

    /// 0018: reviews and comments become events without waking what is done or snoozed.
    #[test]
    fn talk_becomes_events_and_handled_prs_stay_handled() {
        let path = tmp("talk");
        at_schema(&path, 17);
        Connection::open(&path)
            .unwrap()
            .execute_batch(
                "INSERT INTO account (id, login) VALUES (1, 'tom');
                 INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
                 INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'r', 'acme/r');
                 INSERT INTO pull_request (node_id, repo_id, number, title, url, state, created_at,
                     remote_updated_at, summary_fetched_at)
                   VALUES ('D', 1, 1, 'done', 'u', 'OPEN', 't', 't', 't'),
                          ('S', 1, 2, 'snoozed', 'u', 'OPEN', 't', 't', 't');
                 INSERT INTO review (id, pr_id, author_login, state, submitted_at)
                   VALUES ('RV', 'D', 'bob', 'APPROVED', '2026-11-02T00:00:00Z'),
                          ('RP', 'D', 'tom', 'PENDING', NULL);
                 INSERT INTO comment (id, pr_id, author_login, created_at)
                   VALUES ('C1', 'D', 'bob', '2026-11-09T00:00:00Z'),
                          ('C2', 'S', 'bob', '2026-11-03T00:00:00Z');
                 INSERT INTO pr_event (id, pr_id, kind, actor_login, actor_is_bot, occurred_at)
                   VALUES ('E1', 'D', 'COMMIT_PUSHED', 'renovate', 1, '2026-11-01T00:00:00Z');
                 INSERT INTO pr_local_state (pr_id, disposition, done_at, handled_until, snoozed_until)
                   VALUES ('D', 'DONE', '2026-11-05T00:00:00Z', '2026-11-01T00:00:00Z', NULL),
                          ('S', 'SNOOZED', NULL, NULL, '2099-01-01T00:00:00Z');",
            )
            .unwrap();
        let db = Db::open(&path).unwrap();
        db.read(|c| {
            let list = |sql: &str| -> Vec<String> {
                c.prepare(sql)
                    .unwrap()
                    .query_map([], |r| r.get(0))
                    .unwrap()
                    .map(|r| r.unwrap())
                    .collect()
            };
            assert_eq!(
                list("SELECT id || ':' || kind || ':' || actor_login FROM pr_event ORDER BY id"),
                [
                    "C1:COMMENT:bob",
                    "C2:COMMENT:bob",
                    "E1:COMMIT_PUSHED:renovate[bot]",
                    "RV:REVIEW:bob"
                ]
            );
            // The comment made after the PR was marked done is still news.
            assert_eq!(
                list("SELECT pr_id || ':' || handled_until FROM pr_local_state ORDER BY pr_id"),
                ["D:2026-11-02T00:00:00Z", "S:2026-11-03T00:00:00Z"]
            );
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn an_older_database_is_backed_up_with_its_data_before_migrating() {
        let path = tmp("backup");
        at_schema(&path, 3);
        Connection::open(&path)
            .unwrap()
            .execute(
                "INSERT INTO setting (key, value) VALUES ('probe', '\"kept\"')",
                [],
            )
            .unwrap();
        let db = Db::open(&path).unwrap();
        let bak = backup_path(&path, 3);
        assert!(bak.exists(), "backup missing");
        let old = Connection::open(&bak).unwrap();
        assert_eq!(version(&old), 3);
        let probe: String = old
            .query_row("SELECT value FROM setting WHERE key = 'probe'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(probe, "\"kept\"");
        let live: String = db
            .read(|c| {
                Ok(
                    c.query_row("SELECT value FROM setting WHERE key = 'probe'", [], |r| {
                        r.get(0)
                    })?,
                )
            })
            .unwrap();
        assert_eq!(live, "\"kept\"");
    }

    #[test]
    fn a_fresh_or_current_database_makes_no_backup() {
        let path = tmp("nobackup");
        drop(Db::open(&path).unwrap());
        assert!(backups(&path).is_empty());
        drop(Db::open(&path).unwrap());
        assert!(backups(&path).is_empty());
    }

    #[test]
    fn only_the_newest_backups_are_kept() {
        let path = tmp("prune");
        for n in [1, 2, 3, 10] {
            std::fs::write(backup_path(&path, n), "x").unwrap();
        }
        std::fs::write(path.with_file_name("octoloco.db-wal"), "x").unwrap();
        prune_backups(&path, 2);
        assert_eq!(
            backups(&path),
            ["octoloco.db.bak-schema-10", "octoloco.db.bak-schema-3"]
        );
        assert!(path.with_file_name("octoloco.db-wal").exists());
    }

    #[test]
    fn a_newer_database_is_refused_and_left_untouched() {
        let path = tmp("toonew");
        drop(Db::open(&path).unwrap());
        let newer = schema_version() + 4;
        Connection::open(&path)
            .unwrap()
            .pragma_update(None, "user_version", newer as i64)
            .unwrap();
        match Db::open(&path) {
            Err(DbError::TooNew { found, supported }) => {
                assert_eq!((found, supported), (newer, schema_version()));
            }
            other => panic!("expected TooNew, got {:?}", other.err()),
        }
        assert_eq!(version(&Connection::open(&path).unwrap()), newer as i64);
        assert!(backups(&path).is_empty());
    }
}

#[test]
fn the_startup_message_explains_a_newer_database_without_raw_errors() {
    let p = std::path::Path::new("/data/octoloco.db");
    let newer = open_failure_message(
        &DbError::TooNew {
            found: 20,
            supported: 15,
        },
        p,
    );
    assert!(newer.contains("newer version") && newer.contains("/data/octoloco.db"));
    let other = open_failure_message(&DbError::Poisoned, p);
    assert!(other.contains("could not open") && other.contains(".bak-schema-N"));
    assert!(!other.contains("poisoned"), "raw error text leaked");
}
