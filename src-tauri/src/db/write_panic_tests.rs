//! #78 (D1, S9): a panic inside a `Db::write` closure must not poison the
//! writer for good. The panicked write is rolled back, the next write
//! succeeds, and the panic text reaches no error value or table.

use std::path::PathBuf;

use rusqlite::types::Value;

use super::writers::MyTeamRow;
use super::*;

/// Text carried by every forced panic; it must never be stored or returned.
const SECRET: &str = "PANIC-SECRET-78 token=ghp_do_not_store";

fn file_db(tag: &str) -> (Db, PathBuf) {
    let dir = std::env::temp_dir().join(format!("octoloco-i78-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("t.db");
    for ext in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{ext}", path.display()));
    }
    (Db::open(&path).unwrap(), dir)
}

type Snapshot = Vec<(String, Vec<Vec<Value>>)>;

/// Every table in the schema (sqlite_sequence included), every row with
/// its rowid, in rowid order.
fn snapshot(conn: &Connection) -> Snapshot {
    let tables: Vec<String> = {
        let mut st = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .unwrap();
        st.query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert!(tables.len() > 20, "schema not migrated: {tables:?}");
    tables
        .into_iter()
        .map(|t| {
            let mut st = conn
                .prepare(&format!("SELECT rowid, * FROM \"{t}\" ORDER BY rowid"))
                .unwrap();
            let n = st.column_count();
            let rows = st
                .query_map([], |r| (0..n).map(|i| r.get::<_, Value>(i)).collect())
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            (t, rows)
        })
        .collect()
}

/// Snapshot as the writer connection sees it (uncommitted work included).
fn writer_snapshot(db: &Db) -> Snapshot {
    db.write(|c| Ok(snapshot(c))).unwrap()
}

/// Snapshot as a read connection sees it (committed work only).
fn reader_snapshot(db: &Db) -> Snapshot {
    db.read(|c| Ok(snapshot(c))).unwrap()
}

fn assert_no_secret(snap: &Snapshot) {
    for (t, rows) in snap {
        for row in rows {
            for v in row {
                let text = match v {
                    Value::Text(s) => s.clone(),
                    Value::Blob(b) => String::from_utf8_lossy(b).into_owned(),
                    _ => continue,
                };
                assert!(!text.contains("PANIC-SECRET"), "panic text in {t}: {text}");
            }
        }
    }
}

fn assert_clean_error(err: &DbError) {
    assert!(matches!(err, DbError::WriteAborted), "{err:?}");
    for text in [format!("{err}"), format!("{err:?}")] {
        assert!(
            !text.contains("PANIC-SECRET"),
            "panic text in error: {text}"
        );
        assert!(!text.contains("ghp_"), "panic text in error: {text}");
    }
}

/// Seeds committed rows so a rollback has something to keep intact.
fn seed(db: &Db) {
    db.record_sync_run("sync", "t0", "t1", None).unwrap();
    db.replace_my_teams(&[MyTeamRow {
        org_login: "acme".into(),
        team_slug: "core".into(),
    }])
    .unwrap();
}

/// A normal write and read after the panic: no Poisoned, data lands.
fn assert_writer_works(db: &Db) {
    let after_ok = db.record_sync_run("discovery:acme", "t8", "t9", None);
    assert!(after_ok.is_ok(), "next write failed: {after_ok:?}");
    let row = db.sync_state("discovery:acme").unwrap().unwrap();
    assert_eq!(row.last_success.as_deref(), Some("t9"));
    // And a second write through the closure API directly.
    let n: i64 = db
        .write(|c| {
            c.execute(
                "INSERT INTO setting (key, value) VALUES ('after_panic', '1')",
                [],
            )?;
            Ok(c.query_row(
                "SELECT count(*) FROM setting WHERE key = 'after_panic'",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(n, 1);
    let v: String = db
        .read(|c| {
            Ok(c.query_row(
                "SELECT value FROM setting WHERE key = 'after_panic'",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(v, "1");
}

// --- clause 1 + 2: panic with a rusqlite Transaction open ---

#[test]
fn i78_panic_inside_rusqlite_transaction_rolls_back_and_next_write_succeeds() {
    let (db, dir) = file_db("tx");
    seed(&db);
    let before = writer_snapshot(&db);

    let err = db
        .write(|c| -> DbResult<()> {
            let tx = c.transaction()?;
            tx.execute("DELETE FROM my_team", [])?;
            tx.execute(
                "INSERT INTO sync_state (scope, last_started) VALUES ('partial', 't5')",
                [],
            )?;
            tx.execute(
                "UPDATE sync_state SET last_error = 'Network' WHERE scope = 'sync'",
                [],
            )?;
            panic!("{SECRET}");
        })
        .unwrap_err();
    assert_clean_error(&err);

    assert_eq!(writer_snapshot(&db), before, "writer sees no partial rows");
    assert_eq!(reader_snapshot(&db), before, "readers see no partial rows");
    assert_writer_works(&db);
    let after = reader_snapshot(&db);
    assert!(
        !after.iter().any(|(t, rows)| t == "sync_state"
            && rows
                .iter()
                .any(|r| r.contains(&Value::Text("partial".into())))),
        "the panicked write's row never commits later"
    );
    assert_no_secret(&after);
    std::fs::remove_dir_all(dir).ok();
}

// --- clause 1 + 2: panic after a plain-SQL BEGIN, with no Rust guard to roll back ---

#[test]
fn i78_panic_after_plain_begin_is_rolled_back_by_the_writer() {
    let (db, dir) = file_db("begin");
    seed(&db);
    let before = writer_snapshot(&db);

    let err = db
        .write(|c| -> DbResult<()> {
            c.execute_batch(
                "BEGIN IMMEDIATE;
                 DELETE FROM my_team;
                 INSERT INTO sync_state (scope, last_started) VALUES ('partial', 't5');
                 INSERT INTO setting (key, value) VALUES ('half', 'written');",
            )?;
            assert!(!c.is_autocommit());
            std::panic::panic_any(SECRET.to_string());
        })
        .unwrap_err();
    assert_clean_error(&err);

    // The open transaction was rolled back, not left for the next write to commit.
    assert!(db.write(|c| Ok(c.is_autocommit())).unwrap());
    assert_eq!(writer_snapshot(&db), before, "writer sees no partial rows");
    assert_writer_works(&db);
    let after = reader_snapshot(&db);
    assert!(db.sync_state("partial").unwrap().is_none());
    assert_no_secret(&after);
    std::fs::remove_dir_all(dir).ok();
}

// --- clause 1 + 3: a lock that is poisoned anyway is recovered, never Poisoned ---

#[test]
fn i78_poisoned_writer_lock_is_recovered_and_open_work_rolled_back() {
    let (db, dir) = file_db("poison");
    seed(&db);
    let before = writer_snapshot(&db);

    // Poison the mutex directly, bypassing write(): a holder panics with a
    // transaction open on the writer connection.
    std::thread::scope(|s| {
        let h = s.spawn(|| {
            let guard = db.writer.lock().unwrap();
            guard
                .execute_batch(
                    "BEGIN;
                     DELETE FROM sync_state;
                     INSERT INTO setting (key, value) VALUES ('half', 'written');",
                )
                .unwrap();
            panic!("{SECRET}");
        });
        assert!(h.join().is_err());
    });
    assert!(db.writer.is_poisoned());

    // Every later write succeeds; none returns Poisoned.
    for _ in 0..3 {
        let r = db.write(|_| Ok(()));
        assert!(r.is_ok(), "{r:?}");
    }
    assert!(!db.writer.is_poisoned(), "poison is cleared");
    assert_eq!(
        writer_snapshot(&db),
        before,
        "the poisoner's work was rolled back"
    );
    assert_writer_works(&db);
    assert_no_secret(&reader_snapshot(&db));
    std::fs::remove_dir_all(dir).ok();
}

// --- clause 3: repeated panics never poison, never leak, never return Poisoned ---

#[test]
fn i78_repeated_panics_never_poison_or_leak() {
    let (db, dir) = file_db("repeat");
    seed(&db);
    let before = writer_snapshot(&db);
    for i in 0..5 {
        let err = db
            .write(|c| -> DbResult<()> {
                c.execute(
                    "INSERT INTO setting (key, value) VALUES (?1, ?2)",
                    rusqlite::params![format!("k{i}"), SECRET],
                )?;
                c.execute_batch("BEGIN")?;
                c.execute(
                    "INSERT INTO setting (key, value) VALUES ('inner', ?1)",
                    [SECRET],
                )?;
                panic!("{SECRET} #{i}");
            })
            .unwrap_err();
        assert_clean_error(&err);
        assert!(!db.writer.is_poisoned());
        // The autocommit insert before BEGIN is the closure's own committed
        // statement; remove it so only the rolled-back part is under test.
        db.write(|c| Ok(c.execute("DELETE FROM setting WHERE key = ?1", [format!("k{i}")])?))
            .unwrap();
    }
    assert_eq!(writer_snapshot(&db), before);
    assert_writer_works(&db);
    assert_no_secret(&reader_snapshot(&db));
    std::fs::remove_dir_all(dir).ok();
}

// --- D1: the recovery never touches pr_local_state ---

#[test]
fn i78_recovery_leaves_pr_local_state_alone() {
    let (db, dir) = file_db("local");
    let local = |db: &Db| {
        db.read(|c| {
            let mut st = c.prepare("SELECT rowid, * FROM pr_local_state ORDER BY rowid")?;
            let n = st.column_count();
            let rows: Vec<Vec<Value>> = st
                .query_map([], |r| (0..n).map(|i| r.get::<_, Value>(i)).collect())?
                .collect::<Result<_, _>>()?;
            Ok(rows)
        })
        .unwrap()
    };
    db.write(|c| {
        Ok(c.execute(
            "INSERT INTO pr_local_state (pr_id, disposition, pinned, note) VALUES ('PR1', 'DONE', 1, 'mine')",
            [],
        )?)
    })
    .unwrap();
    let before = local(&db);
    assert_eq!(before.len(), 1);
    let err = db
        .write(|c| -> DbResult<()> {
            let tx = c.transaction()?;
            tx.execute("DELETE FROM pr_local_state", [])?;
            panic!("{SECRET}");
        })
        .unwrap_err();
    assert_clean_error(&err);
    assert_eq!(local(&db), before);
    assert_writer_works(&db);
    assert_eq!(local(&db), before);
    std::fs::remove_dir_all(dir).ok();
}
