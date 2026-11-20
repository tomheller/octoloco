//! #79 (S9, D1): the sync_state API writes a version marker (scope, etag,
//! cursor) and clears a scope prefix, with allow-lists, length caps, typed
//! refusals, caller transactions, and no access to pr_local_state.

use rusqlite::types::Value;

use super::*;
use crate::db::open_in_memory;

fn conn() -> Connection {
    open_in_memory().unwrap()
}

fn get(c: &Connection, scope: &str) -> Option<SyncStateRow> {
    read_sync_state(c, scope).unwrap()
}

fn marker<'a>(scope: &'a str, etag: Option<&'a str>, cursor: Option<&'a str>) -> VersionMarker<'a> {
    VersionMarker {
        scope,
        etag,
        cursor,
    }
}

fn scopes(c: &Connection) -> Vec<String> {
    list_sync_states(c)
        .unwrap()
        .into_iter()
        .map(|r| r.scope)
        .collect()
}

/// Every sync_state row with its rowid, for "nothing changed" checks.
fn snapshot(c: &Connection, table: &str) -> Vec<Vec<Value>> {
    let mut st = c
        .prepare(&format!("SELECT rowid, * FROM {table} ORDER BY rowid"))
        .unwrap();
    let n = st.column_count();
    st.query_map([], |r| (0..n).map(|i| r.get::<_, Value>(i)).collect())
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn file_db(tag: &str) -> (Db, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("octoloco-i79-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("t.db");
    for ext in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{ext}", path.display()));
    }
    (Db::open(&path).unwrap(), dir)
}

// --- clause 1: typed write of a version marker ---

#[test]
fn i79_c1_marker_upserts_etag_and_cursor_and_keeps_run_columns() {
    let c = conn();
    record_sync_run(&c, "search:acme:involves", "t1", "t2", Some("Network")).unwrap();
    write_version_marker(
        &c,
        &marker(
            "search:acme:involves",
            Some("W/\"abc123\""),
            Some("Y3Vyc29yOnYyOpHOAAx+/="),
        ),
    )
    .unwrap();
    let r = get(&c, "search:acme:involves").unwrap();
    assert_eq!(r.etag.as_deref(), Some("W/\"abc123\""));
    assert_eq!(r.cursor.as_deref(), Some("Y3Vyc29yOnYyOpHOAAx+/="));
    assert_eq!(r.last_started.as_deref(), Some("t1"));
    assert_eq!(r.last_success, None);
    assert_eq!(r.last_error.as_deref(), Some("Network"));

    // A later marker replaces both; None clears one.
    write_version_marker(&c, &marker("search:acme:involves", Some("\"v2\""), None)).unwrap();
    let r = get(&c, "search:acme:involves").unwrap();
    assert_eq!((r.etag.as_deref(), r.cursor), (Some("\"v2\""), None));
    assert_eq!(r.last_error.as_deref(), Some("Network"));

    // A new scope gets a row with only the marker set.
    write_version_marker(
        &c,
        &marker("detail:PR_kwDO1", None, Some("2026-01-02T03:04:05Z")),
    )
    .unwrap();
    let r = get(&c, "detail:PR_kwDO1").unwrap();
    assert_eq!(r.cursor.as_deref(), Some("2026-01-02T03:04:05Z"));
    assert_eq!(
        (r.etag, r.last_started, r.last_success, r.last_error),
        (None, None, None, None)
    );
}

#[test]
fn i79_c1_length_caps_are_inclusive() {
    let c = conn();
    let scope = format!("s{}", "a".repeat(MAX_SYNC_FIELD_LEN - 1));
    let cursor = "c".repeat(MAX_SYNC_FIELD_LEN);
    let etag = format!("\"{}\"", "e".repeat(MAX_SYNC_FIELD_LEN - 2));
    write_version_marker(&c, &marker(&scope, Some(&etag), Some(&cursor))).unwrap();
    assert_eq!(
        get(&c, &scope).unwrap().cursor.as_deref(),
        Some(cursor.as_str())
    );
    assert_eq!(MAX_SYNC_FIELD_LEN, crate::db::detail::MAX_ID_LEN);
}

#[test]
fn i79_c1_invalid_values_are_refused_typed_with_no_partial_write() {
    let c = conn();
    write_version_marker(&c, &marker("sync:x", Some("\"good\""), Some("cur1"))).unwrap();
    let before = snapshot(&c, "sync_state");
    let long = |n: usize, ch: &str| ch.repeat(n);
    let long_scope = format!("s{}", long(MAX_SYNC_FIELD_LEN, "a"));
    let long_cursor = long(MAX_SYNC_FIELD_LEN + 1, "c");
    let long_etag = format!("\"{}\"", long(MAX_SYNC_FIELD_LEN - 1, "e"));
    let bad_scopes = [
        "",
        " ",
        "sync x",
        "sync:x\n",
        "sync:\0",
        "sync:é",
        "1sync",
        ":sync",
        "sync;DROP",
        "sync'x",
        long_scope.as_str(),
    ];
    for scope in bad_scopes {
        // Valid etag and cursor: the bad scope alone must stop the write.
        let err =
            write_version_marker(&c, &marker(scope, Some("\"new\""), Some("new"))).unwrap_err();
        assert!(
            matches!(err, DbError::InvalidSyncState { field: "scope", .. }),
            "{scope:?}: {err:?}"
        );
    }
    let bad_etags = [
        "",
        "abc",
        "\"",
        "W/abc",
        "w/\"abc\"",
        "\"a\"b\"",
        "\"a\\b\"",
        "\"a b\"",
        "\"a\nb\"",
        "\"é\"",
        long_etag.as_str(),
    ];
    for etag in bad_etags {
        let err = write_version_marker(&c, &marker("sync:x", Some(etag), Some("new"))).unwrap_err();
        assert!(
            matches!(err, DbError::InvalidSyncState { field: "etag", .. }),
            "{etag:?}: {err:?}"
        );
    }
    let bad_cursors = [
        "",
        " ",
        "a b",
        "a\0",
        "a\n",
        "é",
        "a\"b",
        long_cursor.as_str(),
    ];
    for cursor in bad_cursors {
        let err =
            write_version_marker(&c, &marker("sync:x", Some("\"new\""), Some(cursor))).unwrap_err();
        assert!(
            matches!(
                err,
                DbError::InvalidSyncState {
                    field: "cursor",
                    ..
                }
            ),
            "{cursor:?}: {err:?}"
        );
        // The refused value never reaches the error.
        if cursor.len() > 1 {
            assert!(!format!("{err} {err:?}").contains(cursor), "{err:?}");
        }
    }
    assert_eq!(snapshot(&c, "sync_state"), before, "no partial write");
    // Refused on a scope with no row: no row appears.
    assert!(write_version_marker(&c, &marker("sync:y", Some("bad"), None)).is_err());
    assert!(get(&c, "sync:y").is_none());
}

#[test]
fn i79_c1_marker_joins_the_callers_transaction() {
    let mut c = conn();
    // Rolled back with the caller's transaction.
    {
        let tx = c.transaction().unwrap();
        write_version_marker(&tx, &marker("sync:tx", Some("\"a\""), Some("c1"))).unwrap();
        assert!(
            get(&tx, "sync:tx").is_some(),
            "visible inside the transaction"
        );
        tx.rollback().unwrap();
    }
    assert!(get(&c, "sync:tx").is_none());

    // A refusal mid-transaction leaves the caller's earlier writes intact
    // and the transaction usable; commit keeps exactly the valid writes.
    {
        let tx = c.transaction().unwrap();
        write_version_marker(&tx, &marker("sync:tx", Some("\"a\""), Some("c1"))).unwrap();
        assert!(
            write_version_marker(&tx, &marker("sync:tx", Some("\"b\""), Some("bad cursor")))
                .is_err()
        );
        assert!(clear_sync_state_prefix(&tx, "sync").is_err());
        write_version_marker(&tx, &marker("sync:other", None, Some("c2"))).unwrap();
        tx.commit().unwrap();
    }
    let r = get(&c, "sync:tx").unwrap();
    assert_eq!(
        (r.etag.as_deref(), r.cursor.as_deref()),
        (Some("\"a\""), Some("c1"))
    );
    assert!(get(&c, "sync:other").is_some());

    // The clear joins a transaction too.
    {
        let tx = c.transaction().unwrap();
        assert_eq!(clear_sync_state_prefix(&tx, "sync:").unwrap(), 2);
        tx.rollback().unwrap();
    }
    assert_eq!(scopes(&c), ["sync:other", "sync:tx"]);
}

#[test]
fn i79_c1_db_methods_run_on_the_writer() {
    let (db, dir) = file_db("db");
    db.write_version_marker(&marker(
        "sweep:PR1",
        Some("\"e\""),
        Some("2026-01-02T03:04:05Z"),
    ))
    .unwrap();
    db.write_version_marker(&marker("sweep", None, Some("x")))
        .unwrap();
    assert_eq!(
        db.sync_state("sweep:PR1").unwrap().unwrap().etag.as_deref(),
        Some("\"e\"")
    );
    assert!(matches!(
        db.write_version_marker(&marker("sweep:PR1", Some("nope"), None)),
        Err(DbError::InvalidSyncState { field: "etag", .. })
    ));
    assert_eq!(db.clear_sync_state_prefix("sweep:").unwrap(), 1);
    assert!(db.sync_state("sweep:PR1").unwrap().is_none());
    assert!(db.sync_state("sweep").unwrap().is_some());
    std::fs::remove_dir_all(dir).ok();
}

// --- clause 2: clear a scope prefix; look-alikes survive ---

#[test]
fn i79_c2_clear_prefix_removes_only_that_namespace() {
    let c = conn();
    let all = [
        "sweep:PR1",
        "sweep:PR2",
        "sweep:",
        "sweep",
        "sweeper:PR1",
        "SWEEP:PR1",
        "Sweep:PR1",
        "xsweep:PR1",
        "swee:PR1",
        "sweep_:PR1",
        "sweepX:PR1",
        "discovery:acme",
        "discovery:sweep:PR1",
        "sync",
    ];
    for s in all {
        c.execute(
            "INSERT INTO sync_state (scope, last_success) VALUES (?1, 't')",
            [s],
        )
        .unwrap();
    }
    // Look-alike rows the allow-list itself would refuse still survive.
    for s in ["sweep%:PR1", "sweep :PR1", "sweep\u{0}:PR1"] {
        c.execute("INSERT INTO sync_state (scope) VALUES (?1)", [s])
            .unwrap();
    }
    assert_eq!(clear_sync_state_prefix(&c, "sweep:").unwrap(), 3);
    let left = scopes(&c);
    for gone in ["sweep:PR1", "sweep:PR2", "sweep:"] {
        assert!(!left.contains(&gone.to_string()), "{gone} kept");
    }
    for kept in all.iter().skip(3) {
        assert!(left.contains(&kept.to_string()), "{kept} removed");
    }
    for kept in ["sweep%:PR1", "sweep :PR1", "sweep\u{0}:PR1"] {
        assert!(left.contains(&kept.to_string()), "{kept:?} removed");
    }
    // Clearing again is a no-op.
    assert_eq!(clear_sync_state_prefix(&c, "sweep:").unwrap(), 0);
}

#[test]
fn i79_c2_prefix_is_matched_literally_not_as_a_pattern() {
    let c = conn();
    for s in [
        "sweep:PR1",
        "swe_p:PR1",
        "s:a",
        "sx:a",
        "search:acme:involves",
        "search:acme2:involves",
    ] {
        c.execute("INSERT INTO sync_state (scope) VALUES (?1)", [s])
            .unwrap();
    }
    // '_' is a LIKE wildcard; here it only matches itself.
    assert_eq!(clear_sync_state_prefix(&c, "swe_p:").unwrap(), 1);
    assert!(get(&c, "sweep:PR1").is_some());
    // A nested namespace: acme: does not reach acme2:.
    assert_eq!(clear_sync_state_prefix(&c, "search:acme:").unwrap(), 1);
    assert!(get(&c, "search:acme2:involves").is_some());
    // A one-letter namespace does not reach a longer one.
    assert_eq!(clear_sync_state_prefix(&c, "s:").unwrap(), 1);
    assert_eq!(scopes(&c), ["search:acme2:involves", "sweep:PR1", "sx:a"]);
}

#[test]
fn i79_c2_prefix_that_is_not_allow_listed_is_refused_without_deleting() {
    let c = conn();
    for s in ["sweep:PR1", "sweep", "discovery:acme", "sync"] {
        c.execute("INSERT INTO sync_state (scope) VALUES (?1)", [s])
            .unwrap();
    }
    let before = snapshot(&c, "sync_state");
    let long = format!("s{}:", "a".repeat(MAX_SYNC_FIELD_LEN));
    for p in [
        "",
        ":",
        "sweep",
        "s",
        "%",
        "%:",
        "_:",
        "sweep%",
        "sweep :",
        "sweep:\0",
        "1sweep:",
        "swé:",
        long.as_str(),
    ] {
        let err = clear_sync_state_prefix(&c, p).unwrap_err();
        assert!(
            matches!(
                err,
                DbError::InvalidSyncState {
                    field: "prefix",
                    ..
                }
            ),
            "{p:?}: {err:?}"
        );
    }
    assert_eq!(snapshot(&c, "sync_state"), before);
}

// --- clause 3: never read or write pr_local_state ---

#[test]
fn i79_c3_new_calls_leave_pr_local_state_untouched() {
    let c = conn();
    c.execute(
        "INSERT INTO pr_local_state (pr_id, disposition, pinned, note) VALUES ('PR1', 'DONE', 1, 'mine')",
        [],
    )
    .unwrap();
    let before = snapshot(&c, "pr_local_state");
    write_version_marker(&c, &marker("sweep:PR1", Some("\"e\""), Some("c"))).unwrap();
    assert!(write_version_marker(&c, &marker("sweep:PR1", Some("bad"), None)).is_err());
    clear_sync_state_prefix(&c, "sweep:").unwrap();
    assert!(clear_sync_state_prefix(&c, "sweep").is_err());
    assert_eq!(snapshot(&c, "pr_local_state"), before);
}

#[test]
fn i79_c3_new_calls_never_read_pr_local_state() {
    // With pr_local_state gone, any statement that read or wrote it would
    // fail to prepare; both calls still work.
    let c = conn();
    c.execute_batch("DROP VIEW IF EXISTS v_inbox; DROP TABLE pr_local_state;")
        .unwrap();
    write_version_marker(&c, &marker("sweep:PR1", Some("\"e\""), Some("c"))).unwrap();
    assert_eq!(clear_sync_state_prefix(&c, "sweep:").unwrap(), 1);
}
