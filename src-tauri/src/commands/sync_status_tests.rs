//! S9, U3 (#38): `sync_status` reports each scope's last start, last
//! success and last error code from SQLite only, never raw error text,
//! and is registered in the IPC builder and `bindings.ts`.

use super::*;
use crate::db::Db;
use rusqlite::params;
use std::path::PathBuf;

/// A fresh file-backed Db (the read pool needs a file) unique to `tag`.
fn file_db(tag: &str) -> (Db, PathBuf) {
    let dir = std::env::temp_dir().join(format!("octoloco-a38-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    (Db::open(&dir.join("t.db")).unwrap(), dir)
}

/// Writes a row by raw SQL, bypassing the code allow-list.
fn raw_row(
    db: &Db,
    scope: &str,
    started: Option<&str>,
    success: Option<&str>,
    error: Option<&str>,
) {
    db.write(|c| {
        c.execute(
            "INSERT INTO sync_state (scope, last_started, last_success, last_error, cursor, etag)
             VALUES (?1, ?2, ?3, ?4, 'CURSOR_SECRET', 'ETAG_SECRET')",
            params![scope, started, success, error],
        )?;
        Ok(())
    })
    .unwrap();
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

// --- S9 clause 1 (#38): last start, last success and last error code per scope, from the database only ---

#[test]
fn s9_c1_fresh_database_returns_an_empty_list() {
    let (db, dir) = file_db("fresh");
    assert_eq!(sync_status_with(&db).unwrap(), Vec::new());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn s9_c1_reports_runs_recorded_through_the_db_layer() {
    let (db, dir) = file_db("recorded");
    db.record_sync_run("sync", "2026-11-17T10:00:00Z", "2026-11-17T10:01:00Z", None)
        .unwrap();
    db.record_sync_run(
        "discovery:acme",
        "2026-11-17T09:00:00Z",
        "2026-11-17T09:00:30Z",
        None,
    )
    .unwrap();
    db.record_sync_run(
        "discovery:acme",
        "2026-11-17T10:00:00Z",
        "2026-11-17T10:00:30Z",
        Some("RateLimited"),
    )
    .unwrap();

    let got = sync_status_with(&db).unwrap();
    assert_eq!(
        got,
        vec![
            ScopeSyncStatus {
                scope: "sync".into(),
                last_started: Some("2026-11-17T10:00:00Z".into()),
                last_success: Some("2026-11-17T10:01:00Z".into()),
                last_error: None,
            },
            ScopeSyncStatus {
                scope: "discovery:acme".into(),
                last_started: Some("2026-11-17T10:00:00Z".into()),
                last_success: Some("2026-11-17T09:00:30Z".into()),
                last_error: Some(StoredSyncError::Code(SyncErrorCode::RateLimited)),
            },
        ]
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn s9_c1_every_known_code_maps_to_its_enum_value() {
    let (db, dir) = file_db("codes");
    for (i, code) in ALL_CODES.iter().enumerate() {
        raw_row(
            &db,
            &format!("discovery:o{i}"),
            None,
            None,
            Some(code.as_str()),
        );
    }
    let got = sync_status_with(&db).unwrap();
    assert_eq!(got.len(), ALL_CODES.len());
    for (i, code) in ALL_CODES.iter().enumerate() {
        let row = got
            .iter()
            .find(|r| r.scope == format!("discovery:o{i}"))
            .unwrap();
        assert_eq!(row.last_error, Some(StoredSyncError::Code(*code)));
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn s9_c1_scope_with_null_timestamps_is_reported_as_none() {
    let (db, dir) = file_db("nulls");
    raw_row(&db, "detail", None, None, None);
    raw_row(&db, "sync", None, None, Some("Network"));
    let got = sync_status_with(&db).unwrap();
    assert_eq!(
        got,
        vec![
            ScopeSyncStatus {
                scope: "sync".into(),
                last_started: None,
                last_success: None,
                last_error: Some(StoredSyncError::Code(SyncErrorCode::Network)),
            },
            ScopeSyncStatus {
                scope: "detail".into(),
                last_started: None,
                last_success: None,
                last_error: None,
            },
        ]
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn s9_c1_many_scopes_come_back_in_a_fixed_order() {
    let (db, dir) = file_db("order");
    // Inserted shuffled; byte order alone would put `detail` and the
    // discovery scopes before `sync`.
    for scope in [
        "discovery:zeta",
        "zzz-other",
        "discovery:Acme",
        "detail",
        "discovery:acme",
        "aaa-other",
        "sync",
        "discovery:beta",
        "detail:PR_node1",
    ] {
        raw_row(&db, scope, Some("2026-11-17T10:00:00Z"), None, None);
    }
    let order: Vec<String> = sync_status_with(&db)
        .unwrap()
        .into_iter()
        .map(|r| r.scope)
        .collect();
    assert_eq!(
        order,
        [
            "sync",
            "detail",
            "detail:PR_node1",
            "discovery:Acme",
            "discovery:acme",
            "discovery:beta",
            "discovery:zeta",
            "aaa-other",
            "zzz-other",
        ]
    );
    // Same answer on a second read.
    let again: Vec<String> = sync_status_with(&db)
        .unwrap()
        .into_iter()
        .map(|r| r.scope)
        .collect();
    assert_eq!(order, again);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn s9_c1_reads_only_the_database_file() {
    let (db, dir) = file_db("dbonly");
    raw_row(&db, "sync", Some("t1"), Some("t2"), None);
    let first = sync_status_with(&db).unwrap();
    drop(db);
    // Reopening the same file gives the same answer: the data lives there.
    let db = Db::open(&dir.join("t.db")).unwrap();
    assert_eq!(sync_status_with(&db).unwrap(), first);
    let _ = std::fs::remove_dir_all(dir);
}

// --- S9 clause 2 (#38): never calls gh and never returns raw error text ---

#[test]
fn s9_c2_hostile_stored_text_comes_back_as_unknown() {
    let (db, dir) = file_db("hostile");
    let long = "A".repeat(500);
    let hostile = [
        "Rate Limited",
        "RateLimited\n",
        "RateLimited\nghp_SECRET_TOKEN",
        "gh: HTTP 401 Bad credentials (ghp_SECRET_TOKEN)",
        "ratelimited",
        " RateLimited",
        "\"RateLimited\"",
        "",
        "Unknown",
        "Code",
        long.as_str(),
    ];
    for (i, text) in hostile.iter().enumerate() {
        raw_row(&db, &format!("discovery:h{i:02}"), None, None, Some(text));
    }
    let got = sync_status_with(&db).unwrap();
    assert_eq!(got.len(), hostile.len());
    for row in &got {
        assert_eq!(
            row.last_error,
            Some(StoredSyncError::Unknown),
            "{} must map to Unknown",
            row.scope
        );
    }
    // Nothing stored leaks through serialization either.
    let json = serde_json::to_string(&got).unwrap();
    for needle in [
        "SECRET",
        "Bad credentials",
        "Rate Limited",
        "AAAAAAAA",
        "CURSOR",
        "ETAG",
    ] {
        assert!(!json.contains(needle), "{needle} leaked: {json}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn s9_c2_from_stored_accepts_exact_names_only() {
    for code in ALL_CODES {
        assert_eq!(
            StoredSyncError::from_stored(code.as_str()),
            StoredSyncError::Code(code)
        );
        let padded = format!("{} ", code.as_str());
        assert_eq!(
            StoredSyncError::from_stored(&padded),
            StoredSyncError::Unknown
        );
        let lower = code.as_str().to_lowercase();
        assert_eq!(
            StoredSyncError::from_stored(&lower),
            StoredSyncError::Unknown
        );
    }
}

#[test]
fn s9_c2_serialized_error_is_a_typed_code() {
    let ok = serde_json::to_value(StoredSyncError::Code(SyncErrorCode::Forbidden)).unwrap();
    assert_eq!(ok, serde_json::json!({ "Code": "Forbidden" }));
    let unknown = serde_json::to_value(StoredSyncError::Unknown).unwrap();
    assert_eq!(unknown, serde_json::json!("Unknown"));
}

/// The command's source (tests excluded) reaches no gh client, process or
/// network API: it only takes a `Db`.
#[test]
fn s9_c2_command_source_never_reaches_gh_or_the_network() {
    let src = include_str!("sync_status.rs");
    let body = src.split("#[cfg(test)]").next().unwrap();
    for banned in [
        "crate::gh",
        "gh::",
        "GhClient",
        "RealGhClient",
        "std::process",
        "Command::new",
        "reqwest",
        "TcpStream",
        "tokio::net",
        "async fn",
    ] {
        assert!(!body.contains(banned), "sync_status.rs uses {banned}");
    }
}

// --- S9 clause 3 (#38): registered in the IPC builder and bindings.ts is regenerated ---

#[test]
fn s9_c3_bindings_expose_sync_status_with_typed_codes() {
    let committed = include_str!("../../../src/lib/bindings.ts");
    for needle in [
        "syncStatus: (options?: InvokeOptions) => __TAURI_INVOKE<ScopeSyncStatus_Serialize[]>(\"sync_status\"",
        "export type ScopeSyncStatus_Serialize = {",
        "last_started: string | null,",
        "last_success: string | null,",
        "last_error: StoredSyncError | null,",
        "{ Code: SyncErrorCode } | ",
        "\"Unknown\";",
    ] {
        assert!(committed.contains(needle), "bindings.ts lacks {needle}");
    }
}

#[test]
fn s9_c3_ipc_builder_registers_sync_status() {
    let dir = std::env::temp_dir().join(format!("octoloco-a38-ipc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("bindings.ts");
    crate::ipc_builder()
        .export(specta_typescript::Typescript::default(), &path)
        .unwrap();
    let fresh = std::fs::read_to_string(&path).unwrap();
    assert!(fresh.contains("__TAURI_INVOKE<ScopeSyncStatus_Serialize[]>(\"sync_status\""));
    let _ = std::fs::remove_dir_all(dir);
}
