//! S9 (#30): the db layer owns `sync_state`: upsert a run, read by scope,
//! list all scopes; `last_error` only holds short error codes.

use super::*;
use crate::db::open_in_memory;
use crate::events::SyncErrorCode;

fn conn() -> Connection {
    open_in_memory().unwrap()
}

fn get(c: &Connection, scope: &str) -> SyncStateRow {
    read_sync_state(c, scope).unwrap().unwrap()
}

fn file_db(tag: &str) -> (Db, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("octoloco-a30-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("t.db");
    let _ = std::fs::remove_file(&path);
    (Db::open(&path).unwrap(), dir)
}

const ALL_CODES: [SyncErrorCode; 9] = [
    SyncErrorCode::GhMissing,
    SyncErrorCode::NotAuthenticated,
    SyncErrorCode::RateLimited,
    SyncErrorCode::Network,
    SyncErrorCode::GraphQl,
    SyncErrorCode::Parse,
    SyncErrorCode::Forbidden,
    SyncErrorCode::MissingNodeId,
    SyncErrorCode::Database,
];

// --- S9 clause 1 (#30): the upsert keeps last_success when a run fails ---

#[test]
fn s9_c1_failed_run_keeps_last_success_and_stores_the_code() {
    let c = conn();
    record_sync_run(&c, "sync", "t1", "t2", None).unwrap();
    record_sync_run(&c, "sync", "t3", "t4", Some("RateLimited")).unwrap();
    let r = get(&c, "sync");
    assert_eq!(r.last_started.as_deref(), Some("t3"));
    assert_eq!(r.last_success.as_deref(), Some("t2"));
    assert_eq!(r.last_error.as_deref(), Some("RateLimited"));
    // A second failure keeps the same last_success and replaces the code.
    record_sync_run(&c, "sync", "t5", "t6", Some("Network")).unwrap();
    let r = get(&c, "sync");
    assert_eq!(r.last_started.as_deref(), Some("t5"));
    assert_eq!(r.last_success.as_deref(), Some("t2"));
    assert_eq!(r.last_error.as_deref(), Some("Network"));
}

#[test]
fn s9_c1_first_run_failing_has_no_last_success() {
    let c = conn();
    record_sync_run(&c, "discovery:acme", "t1", "t2", Some("Forbidden")).unwrap();
    let r = get(&c, "discovery:acme");
    assert_eq!(r.last_started.as_deref(), Some("t1"));
    assert_eq!(r.last_success, None);
    assert_eq!(r.last_error.as_deref(), Some("Forbidden"));
}

#[test]
fn s9_c1_upsert_never_touches_cursor_or_etag_or_other_scopes() {
    let c = conn();
    c.execute(
        "INSERT INTO sync_state (scope, cursor, etag) VALUES ('sync', 'cur', 'tag')",
        [],
    )
    .unwrap();
    record_sync_run(&c, "discovery:acme", "a1", "a2", None).unwrap();
    record_sync_run(&c, "sync", "t1", "t2", Some("Parse")).unwrap();
    record_sync_run(&c, "sync", "t3", "t4", None).unwrap();
    let r = get(&c, "sync");
    assert_eq!(
        (r.cursor.as_deref(), r.etag.as_deref()),
        (Some("cur"), Some("tag"))
    );
    let n: i64 = c
        .query_row("SELECT count(*) FROM sync_state", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 2);
    assert_eq!(
        get(&c, "discovery:acme").last_success.as_deref(),
        Some("a2")
    );
}

#[test]
fn s9_c1_every_sync_error_code_is_accepted() {
    let c = conn();
    for code in ALL_CODES {
        record_sync_run(&c, "sync", "t1", "t2", Some(code.as_str())).unwrap();
        assert_eq!(get(&c, "sync").last_error.as_deref(), Some(code.as_str()));
    }
    let max = "A".repeat(MAX_ERROR_CODE_LEN);
    record_sync_run(&c, "sync", "t1", "t2", Some(&max)).unwrap();
    record_sync_run(&c, "sync", "t1", "t2", Some("E_2")).unwrap();
}

#[test]
fn s9_c1_error_that_is_not_a_short_code_is_refused_without_writing() {
    let c = conn();
    record_sync_run(&c, "sync", "t1", "t2", None).unwrap();
    let before = get(&c, "sync");
    let too_long = "A".repeat(MAX_ERROR_CODE_LEN + 1);
    let bad: [&str; 12] = [
        "",
        " ",
        "Rate Limited",
        "gh: HTTP 502 Bad Gateway",
        "Network\n",
        "Net\0work",
        "Net\u{7}work",
        "_Network",
        "1Network",
        "Network-error",
        "Réseau",
        &too_long,
    ];
    for code in bad {
        let err = record_sync_run(&c, "sync", "t9", "t9", Some(code)).unwrap_err();
        assert!(matches!(err, DbError::InvalidSyncErrorCode(_)), "{code:?}");
        assert_eq!(get(&c, "sync"), before, "{code:?} changed the row");
    }
    // Refused on a scope with no row: no row is created.
    assert!(record_sync_run(&c, "discovery:x", "t1", "t2", Some("bad code")).is_err());
    assert_eq!(read_sync_state(&c, "discovery:x").unwrap(), None);
}

#[test]
fn s9_c1_db_method_upserts_on_the_writer() {
    let (db, dir) = file_db("c1");
    db.record_sync_run("sync", "t1", "t2", None).unwrap();
    db.record_sync_run("sync", "t3", "t4", Some("Database"))
        .unwrap();
    let r = db.sync_state("sync").unwrap().unwrap();
    assert_eq!(
        (
            r.last_started.as_deref(),
            r.last_success.as_deref(),
            r.last_error.as_deref()
        ),
        (Some("t3"), Some("t2"), Some("Database"))
    );
    assert!(matches!(
        db.record_sync_run("sync", "t5", "t6", Some("oops: free text")),
        Err(DbError::InvalidSyncErrorCode(_))
    ));
    drop(db);
    let _ = std::fs::remove_dir_all(&dir);
}

// --- S9 clause 2 (#30): sync_state is read by scope (and listed) ---

#[test]
fn s9_c2_read_by_scope_returns_that_row_only() {
    let c = conn();
    assert_eq!(read_sync_state(&c, "sync").unwrap(), None);
    record_sync_run(&c, "sync", "s1", "s2", None).unwrap();
    record_sync_run(&c, "discovery:acme", "a1", "a2", Some("Network")).unwrap();
    record_sync_run(&c, "discovery:beta", "b1", "b2", None).unwrap();
    assert_eq!(
        get(&c, "discovery:acme"),
        SyncStateRow {
            scope: "discovery:acme".into(),
            last_started: Some("a1".into()),
            last_success: None,
            last_error: Some("Network".into()),
            cursor: None,
            etag: None,
        }
    );
    assert_eq!(get(&c, "sync").last_success.as_deref(), Some("s2"));
    assert_eq!(read_sync_state(&c, "discovery:").unwrap(), None);
    assert_eq!(read_sync_state(&c, "discovery:%").unwrap(), None);
}

#[test]
fn s9_c2_list_returns_every_scope_in_order() {
    let c = conn();
    assert!(list_sync_states(&c).unwrap().is_empty());
    record_sync_run(&c, "sync", "s1", "s2", None).unwrap();
    record_sync_run(&c, "discovery:beta", "b1", "b2", None).unwrap();
    record_sync_run(&c, "discovery:acme", "a1", "a2", Some("Parse")).unwrap();
    let rows = list_sync_states(&c).unwrap();
    let scopes: Vec<&str> = rows.iter().map(|r| r.scope.as_str()).collect();
    assert_eq!(scopes, ["discovery:acme", "discovery:beta", "sync"]);
    assert_eq!(rows[0], get(&c, "discovery:acme"));
}

#[test]
fn s9_c2_db_methods_read_from_the_pool() {
    let (db, dir) = file_db("c2");
    assert_eq!(db.sync_state("sync").unwrap(), None);
    db.record_sync_run("sync", "s1", "s2", None).unwrap();
    db.record_sync_run("discovery:acme", "a1", "a2", Some("Network"))
        .unwrap();
    assert_eq!(
        db.sync_state("sync")
            .unwrap()
            .unwrap()
            .last_success
            .as_deref(),
        Some("s2")
    );
    let scopes: Vec<String> = db
        .sync_states()
        .unwrap()
        .into_iter()
        .map(|r| r.scope)
        .collect();
    assert_eq!(scopes, ["discovery:acme", "sync"]);
    drop(db);
    let _ = std::fs::remove_dir_all(&dir);
}

// --- S9 clause 3 (#30): a later success clears last_error ---

#[test]
fn s9_c3_success_after_failure_clears_last_error() {
    let c = conn();
    record_sync_run(&c, "sync", "t1", "t2", Some("RateLimited")).unwrap();
    record_sync_run(&c, "sync", "t3", "t4", None).unwrap();
    let r = get(&c, "sync");
    assert_eq!(r.last_error, None);
    assert_eq!(r.last_success.as_deref(), Some("t4"));
    assert_eq!(r.last_started.as_deref(), Some("t3"));
    // fail, succeed, fail, succeed: the error never lingers past a success.
    for (i, err) in [Some("Network"), None, Some("Parse"), None]
        .into_iter()
        .enumerate()
    {
        let (s, f) = (format!("u{i}a"), format!("u{i}b"));
        record_sync_run(&c, "sync", &s, &f, err).unwrap();
        let r = get(&c, "sync");
        assert_eq!(r.last_error.as_deref(), err);
        if err.is_none() {
            assert_eq!(r.last_success.as_deref(), Some(f.as_str()));
        }
    }
}

// --- S9 clauses 1-3 (#30): same rows as the app's pre-#30 record_sync_state (#20) ---

#[test]
fn s9_db_api_matches_the_app_writer_row_for_row() {
    use crate::commands::sync::record_sync_state as app_record;
    let (app_db, d1) = file_db("app");
    let (our_db, d2) = file_db("ours");
    let runs: [(&str, Option<SyncErrorCode>); 7] = [
        ("sync", Some(SyncErrorCode::Network)),
        ("sync", None),
        ("discovery:acme", None),
        ("sync", Some(SyncErrorCode::RateLimited)),
        ("discovery:acme", Some(SyncErrorCode::Forbidden)),
        ("discovery:beta", Some(SyncErrorCode::GhMissing)),
        ("sync", None),
    ];
    for (i, (scope, err)) in runs.into_iter().enumerate() {
        let (s, f) = (format!("{i}s"), format!("{i}f"));
        app_record(&app_db, scope, &s, &f, err).unwrap();
        our_db
            .record_sync_run(scope, &s, &f, err.map(SyncErrorCode::as_str))
            .unwrap();
        assert_eq!(
            app_db.sync_states().unwrap(),
            our_db.sync_states().unwrap(),
            "run {i}"
        );
    }
    drop((app_db, our_db));
    let _ = std::fs::remove_dir_all(&d1);
    let _ = std::fs::remove_dir_all(&d2);
}
