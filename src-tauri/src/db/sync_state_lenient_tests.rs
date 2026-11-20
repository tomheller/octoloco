//! S9/D1 (#81): `Db::sync_state` and `Db::sync_states` read a row whose
//! `cursor` or `etag` holds a blob, non-UTF-8 text, a number or NULL as an
//! absent value for that column, never failing the call or hiding the row's
//! scope and timestamps; the closure sweep's due check still sees the
//! stored `last_started` of such a row.

use super::*;
use crate::commands::sync::{NoSweep, SweepPhase};

fn file_db(tag: &str) -> (Db, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("octoloco-a81-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("t.db");
    let _ = std::fs::remove_file(&path);
    (Db::open(&path).unwrap(), dir)
}

/// SQL literals for every odd value a corrupted column can hold. Numbers
/// only stay numbers in a column without TEXT affinity (see
/// [`drop_text_affinity`]); in the migrated table SQLite stores them as text.
const ODD: [(&str, &str); 5] = [
    ("blob", "X'00FF10'"),
    ("non_utf8", "CAST(X'C328FF' AS TEXT)"),
    ("integer", "42"),
    ("real", "1.5"),
    ("null", "NULL"),
];

/// Rebuilds `sync_state` with untyped `cursor`/`etag` columns, so a number
/// written there is stored as a number (as a hand-edited or foreign-written
/// database could hold), not converted to text by TEXT affinity.
fn drop_text_affinity(db: &Db) {
    db.write(|c| {
        c.execute_batch(
            "DROP TABLE sync_state;
             CREATE TABLE sync_state (
               scope TEXT PRIMARY KEY, cursor, etag,
               last_started TEXT, last_success TEXT, last_error TEXT);",
        )?;
        Ok(())
    })
    .unwrap();
}

fn exec(db: &Db, sql: &str) {
    db.write(|c| {
        c.execute_batch(sql)?;
        Ok(())
    })
    .unwrap();
}

/// Writes one good row and, per odd value, one row with that value in
/// `cursor` and one with it in `etag`, each with its own timestamps.
fn seed(db: &Db) {
    exec(
        db,
        "INSERT INTO sync_state (scope, last_started, last_success, last_error, cursor, etag)
         VALUES ('good', 's0', 'ok0', NULL, 'Y3Vyc29yOjE=', 'W/\"abc\"')",
    );
    for (i, (tag, lit)) in ODD.iter().enumerate() {
        exec(
            db,
            &format!(
                "INSERT INTO sync_state (scope, last_started, last_success, last_error, cursor, etag)
                 VALUES ('cursor:{tag}', 'sc{i}', 'oc{i}', 'Network', {lit}, '\"e{i}\"');
                 INSERT INTO sync_state (scope, last_started, last_success, last_error, cursor, etag)
                 VALUES ('etag:{tag}', 'se{i}', 'oe{i}', NULL, 'c{i}', {lit});"
            ),
        );
    }
}

fn odd_row(scope: &str, started: &str, success: &str, error: Option<&str>) -> SyncStateRow {
    SyncStateRow {
        scope: scope.into(),
        last_started: Some(started.into()),
        last_success: Some(success.into()),
        last_error: error.map(Into::into),
        cursor: None,
        etag: None,
    }
}

fn expected() -> Vec<SyncStateRow> {
    let mut rows = vec![SyncStateRow {
        scope: "good".into(),
        last_started: Some("s0".into()),
        last_success: Some("ok0".into()),
        last_error: None,
        cursor: Some("Y3Vyc29yOjE=".into()),
        etag: Some("W/\"abc\"".into()),
    }];
    for (i, (tag, _)) in ODD.iter().enumerate() {
        let mut c = odd_row(
            &format!("cursor:{tag}"),
            &format!("sc{i}"),
            &format!("oc{i}"),
            Some("Network"),
        );
        c.etag = Some(format!("\"e{i}\""));
        let mut e = odd_row(
            &format!("etag:{tag}"),
            &format!("se{i}"),
            &format!("oe{i}"),
            None,
        );
        e.cursor = Some(format!("c{i}"));
        rows.push(c);
        rows.push(e);
    }
    rows.sort_by(|a, b| a.scope.cmp(&b.scope));
    rows
}

fn assert_reads(db: &Db) {
    let want = expected();
    assert_eq!(db.sync_states().unwrap(), want);
    for row in &want {
        assert_eq!(
            db.sync_state(&row.scope).unwrap().as_ref(),
            Some(row),
            "{}",
            row.scope
        );
    }
}

// --- clause 1: odd cursor/etag values read as absent, beside good rows ---

#[test]
fn a81_c1_odd_cursor_and_etag_read_as_absent_beside_good_rows() {
    let (db, dir) = file_db("c1");
    drop_text_affinity(&db);
    seed(&db);
    // The fixtures really hold the odd storage classes.
    let kinds: Vec<(String, String)> = db
        .read(|c| {
            let mut s = c.prepare(
                "SELECT scope, typeof(cursor) FROM sync_state WHERE scope LIKE 'cursor:%' ORDER BY scope",
            )?;
            let r = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(r.collect::<Result<Vec<_>, _>>()?)
        })
        .unwrap();
    let kinds: Vec<(&str, &str)> = kinds
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    assert_eq!(
        kinds,
        [
            ("cursor:blob", "blob"),
            ("cursor:integer", "integer"),
            ("cursor:non_utf8", "text"),
            ("cursor:null", "null"),
            ("cursor:real", "real"),
        ]
    );
    assert_reads(&db);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a81_c1_odd_values_in_the_migrated_table_never_fail_the_read() {
    // Same fixtures in the real (TEXT-affinity) table: blob, non-UTF-8 and
    // NULL read as absent; a number is stored by SQLite as its text form,
    // which is valid text and so reads back as that exact text.
    let (db, dir) = file_db("c1m");
    seed(&db);
    let mut want = expected();
    for r in &mut want {
        match r.scope.as_str() {
            "cursor:integer" => r.cursor = Some("42".into()),
            "cursor:real" => r.cursor = Some("1.5".into()),
            "etag:integer" => r.etag = Some("42".into()),
            "etag:real" => r.etag = Some("1.5".into()),
            _ => {}
        }
    }
    assert_eq!(db.sync_states().unwrap(), want);
    for row in &want {
        assert_eq!(
            db.sync_state(&row.scope).unwrap().as_ref(),
            Some(row),
            "{}",
            row.scope
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}

// --- clause 2: the sweep's due check still reads such a row's last_started ---

const NOW: &str = "2026-11-20T08:00:00Z";
const RECENT: &str = "2026-11-20T07:59:00Z";

#[test]
fn a81_c2_corrupted_sweep_cursor_does_not_make_the_sweep_due_early() {
    for (tag, lit) in ODD {
        let (db, dir) = file_db(&format!("c2-{tag}"));
        drop_text_affinity(&db);
        let phase = SweepPhase::new(NoSweep);
        // Control: with no stored row the sweep is due.
        assert!(phase.is_due(&db, NOW), "{tag}: control");
        exec(
            &db,
            &format!(
                "INSERT INTO sync_state (scope, last_started, last_success, cursor, etag)
                 VALUES ('sweep', '{RECENT}', '{RECENT}', {lit}, {lit})"
            ),
        );
        // The real app reader still returns the row and its last_started...
        let r = crate::commands::sync::read_sync_state(&db, crate::sync::sweep::SWEEP_RUN_SCOPE)
            .unwrap()
            .expect("sweep row");
        assert_eq!(r.last_started.as_deref(), Some(RECENT), "{tag}");
        assert_eq!(phase.last_sweep(&db).as_deref(), Some(RECENT), "{tag}");
        // ...so a sweep one minute ago is not due again.
        assert!(!phase.is_due(&db, NOW), "{tag}: swept a minute ago");
        let _ = std::fs::remove_dir_all(dir);
    }
}

// --- clause 3: valid text values keep their exact text ---

#[test]
fn a81_c3_valid_text_values_keep_their_exact_text() {
    let (db, dir) = file_db("c3");
    for (scope, cursor, etag) in [
        ("discovery:acme", "Y3Vyc29yOnYyOpHOAAAB", "\"0123abcd\""),
        ("detail:PR_kwDO", "2026-11-20T07:59:00Z", "W/\"x-y.z\""),
        ("odd:text", " spaced ", "ünïcødé"),
        ("empty:text", "", ""),
    ] {
        exec(
            &db,
            &format!(
                "INSERT INTO sync_state (scope, cursor, etag) VALUES ('{scope}', '{cursor}', '{etag}')"
            ),
        );
        let r = db.sync_state(scope).unwrap().unwrap();
        assert_eq!(r.cursor.as_deref(), Some(cursor), "{scope}");
        assert_eq!(r.etag.as_deref(), Some(etag), "{scope}");
    }
    let _ = std::fs::remove_dir_all(dir);
}
