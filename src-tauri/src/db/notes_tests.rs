//! D9: notes and checklists round-trip, survive remote upserts, stay local.

use super::*;
use crate::db::open_in_memory;

const AT: &str = "2026-11-20T10:00:00Z";

fn item(label: &str, checked: bool) -> ChecklistItem {
    ChecklistItem {
        label: label.into(),
        checked,
    }
}

fn has_table(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name=?1",
        [name],
        |r| r.get::<_, i64>(0),
    )
    .unwrap()
        == 1
}

fn seed_pr(conn: &Connection) {
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'alice');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'r', 'acme/r');
         INSERT INTO pull_request (node_id, repo_id, number, title, url, state, created_at,
             remote_updated_at, summary_fetched_at)
           VALUES ('PR1', 1, 1, 'old', 'u', 'OPEN', 't', 't', 't');",
    )
    .unwrap();
}

fn resync(conn: &Connection) {
    conn.execute_batch(
        "INSERT OR REPLACE INTO pull_request (node_id, repo_id, number, title, url, state,
             created_at, remote_updated_at, summary_fetched_at)
           VALUES ('PR1', 1, 1, 'new', 'u', 'OPEN', 't', 't2', 't2');
         DELETE FROM pull_request;
         INSERT INTO pull_request (node_id, repo_id, number, title, url, state,
             created_at, remote_updated_at, summary_fetched_at)
           VALUES ('PR1', 1, 1, 'newer', 'u', 'OPEN', 't', 't3', 't3');",
    )
    .unwrap();
}

#[test]
fn migration_creates_note_storage() {
    let conn = open_in_memory().unwrap();
    assert!(has_table(&conn, "pr_note"));
}

#[test]
fn migration_creates_checklist_storage() {
    let conn = open_in_memory().unwrap();
    assert!(has_table(&conn, "pr_checklist_item"));
}

#[test]
fn note_round_trips_and_is_per_pr() {
    let conn = open_in_memory().unwrap();
    assert_eq!(get_pr_note(&conn, "PR1").unwrap(), None);
    set_pr_note(&conn, "PR1", "check the \"edge\" case\nline two", AT).unwrap();
    set_pr_note(&conn, "PR2", "other", AT).unwrap();
    assert_eq!(
        get_pr_note(&conn, "PR1").unwrap().as_deref(),
        Some("check the \"edge\" case\nline two")
    );
    assert_eq!(get_pr_note(&conn, "PR2").unwrap().as_deref(), Some("other"));
}

#[test]
fn checklist_round_trips_in_order_with_checked_state() {
    let mut conn = open_in_memory().unwrap();
    let items = vec![
        item("tests", true),
        item("docs", false),
        item("tests", false),
    ];
    set_pr_checklist(&mut conn, "PR1", &items).unwrap();
    set_pr_checklist(&mut conn, "PR2", &[item("x", true)]).unwrap();
    assert_eq!(get_pr_checklist(&conn, "PR1").unwrap(), items);
    assert_eq!(
        get_pr_checklist(&conn, "PR2").unwrap(),
        vec![item("x", true)]
    );
    assert!(get_pr_checklist(&conn, "PR3").unwrap().is_empty());
}

#[test]
fn updating_and_clearing_note_gives_expected_values() {
    let conn = open_in_memory().unwrap();
    set_pr_note(&conn, "PR1", "first", AT).unwrap();
    set_pr_note(&conn, "PR1", "second", "2026-11-21T10:00:00Z").unwrap();
    assert_eq!(
        get_pr_note(&conn, "PR1").unwrap().as_deref(),
        Some("second")
    );
    let at: String = conn
        .query_row(
            "SELECT updated_at FROM pr_note WHERE pr_id='PR1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(at, "2026-11-21T10:00:00Z");
    set_pr_note(&conn, "PR1", "", AT).unwrap();
    assert_eq!(get_pr_note(&conn, "PR1").unwrap(), None);
    let n: i64 = conn
        .query_row("SELECT count(*) FROM pr_note", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
}

#[test]
fn updating_and_clearing_checklist_gives_expected_values() {
    let mut conn = open_in_memory().unwrap();
    set_pr_checklist(&mut conn, "PR1", &[item("a", false), item("b", false)]).unwrap();
    set_pr_checklist(&mut conn, "PR1", &[item("a", true)]).unwrap();
    assert_eq!(
        get_pr_checklist(&conn, "PR1").unwrap(),
        vec![item("a", true)]
    );
    set_pr_checklist(&mut conn, "PR1", &[]).unwrap();
    assert!(get_pr_checklist(&conn, "PR1").unwrap().is_empty());
}

#[test]
fn refusals_name_the_field_and_write_nothing() {
    let mut conn = open_in_memory().unwrap();
    assert!(matches!(
        set_pr_note(&conn, "bad id", "x", AT),
        Err(DbError::InvalidLocalState { field: "pr_id", .. })
    ));
    assert!(matches!(
        set_pr_note(&conn, "PR1", "x", "yesterday"),
        Err(DbError::InvalidLocalState {
            field: "updated_at",
            ..
        })
    ));
    assert!(matches!(
        set_pr_note(&conn, "PR1", &"x".repeat(MAX_NOTE_LEN + 1), AT),
        Err(DbError::InvalidLocalState { field: "note", .. })
    ));
    set_pr_checklist(&mut conn, "PR1", &[item("keep", true)]).unwrap();
    assert!(matches!(
        set_pr_checklist(&mut conn, "PR1", &[item("ok", false), item("  ", false)]),
        Err(DbError::InvalidLocalState { field: "label", .. })
    ));
    assert_eq!(
        get_pr_checklist(&conn, "PR1").unwrap(),
        vec![item("keep", true)]
    );
    assert_eq!(get_pr_note(&conn, "PR1").unwrap(), None);
}

#[test]
fn remote_upserts_preserve_local_note() {
    let conn = open_in_memory().unwrap();
    seed_pr(&conn);
    set_pr_note(&conn, "PR1", "mine", AT).unwrap();
    resync(&conn);
    assert_eq!(get_pr_note(&conn, "PR1").unwrap().as_deref(), Some("mine"));
}

#[test]
fn remote_upserts_preserve_local_checklist() {
    let mut conn = open_in_memory().unwrap();
    seed_pr(&conn);
    let items = vec![item("a", true), item("b", false)];
    set_pr_checklist(&mut conn, "PR1", &items).unwrap();
    resync(&conn);
    assert_eq!(get_pr_checklist(&conn, "PR1").unwrap(), items);
}

#[test]
fn no_github_write_path_exists() {
    // The module talks to SQLite only: no network or GitHub client is imported.
    let src = include_str!("notes.rs");
    let code = src.split("#[cfg(test)]").next().unwrap();
    for banned in ["github", "reqwest", "graphql", "http", "octocrab"] {
        let hits = code
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .any(|l| l.to_ascii_lowercase().contains(banned));
        assert!(!hits, "notes.rs must not reference {banned}");
    }
}
