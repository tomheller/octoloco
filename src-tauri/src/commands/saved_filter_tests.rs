//! U27: the saved filter commands are registered and persisted in
//! `saved_filter`; saving then listing returns the filter, and removing
//! deletes it. Refusals are typed and write nothing.

use super::*;
use std::path::PathBuf;

const QUERY: &str = r#"{"v":1,"name":"","filters":{"repos":["acme/r"]}}"#;

struct TempDb {
    db: Db,
    dir: PathBuf,
}

impl Drop for TempDb {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn temp_db(tag: &str) -> TempDb {
    let dir = std::env::temp_dir().join(format!("octoloco-u27-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("t.db")).unwrap();
    TempDb { db, dir }
}

fn table_count(db: &Db) -> i64 {
    db.read(|c| Ok(c.query_row("SELECT count(*) FROM saved_filter", [], |r| r.get(0))?))
        .unwrap()
}

/// Clause 1 (persisted in saved_filter) and clause 2 (save, then list).
#[test]
fn clause_2_u27_saving_then_listing_returns_the_filter() {
    let t = temp_db("save");
    assert!(list_saved_filters_with(&t.db).unwrap().is_empty());
    let id = save_saved_filter_with(&t.db, "  Mine  ", QUERY).unwrap();
    assert_eq!(table_count(&t.db), 1);
    // Clause 1: the save is persisted in saved_filter.
    let rows = list_saved_filters_with(&t.db).unwrap();
    assert_eq!(
        rows,
        vec![SavedFilterRow {
            id,
            name: "Mine".into(),
            query_json: QUERY.into(),
        }]
    );
}

#[test]
fn clause_2_u27_list_keeps_save_order() {
    let t = temp_db("order");
    let a = save_saved_filter_with(&t.db, "first", QUERY).unwrap();
    let b = save_saved_filter_with(&t.db, "second", QUERY).unwrap();
    let names: Vec<_> = list_saved_filters_with(&t.db)
        .unwrap()
        .into_iter()
        .map(|r| (r.id, r.name))
        .collect();
    assert_eq!(names, vec![(a, "first".into()), (b, "second".into())]);
}

/// Clause 2: removing a saved filter deletes it.
#[test]
fn clause_2_u27_removing_deletes_the_filter() {
    let t = temp_db("remove");
    let keep = save_saved_filter_with(&t.db, "keep", QUERY).unwrap();
    let gone = save_saved_filter_with(&t.db, "gone", QUERY).unwrap();
    remove_saved_filter_with(&t.db, gone).unwrap();
    let ids: Vec<_> = list_saved_filters_with(&t.db)
        .unwrap()
        .into_iter()
        .map(|r| r.id)
        .collect();
    assert_eq!(ids, vec![keep]);
    assert_eq!(table_count(&t.db), 1);
}

#[test]
fn clause_1_u27_remove_of_a_missing_id_is_not_found() {
    let t = temp_db("missing");
    assert_eq!(
        remove_saved_filter_with(&t.db, 42),
        Err(SavedFilterError::NotFound)
    );
}

#[test]
fn clause_1_u27_bad_name_or_query_is_refused_and_writes_nothing() {
    let t = temp_db("refuse");
    assert_eq!(
        save_saved_filter_with(&t.db, "   ", QUERY),
        Err(SavedFilterError::BadName)
    );
    let long = "x".repeat(MAX_NAME_CHARS + 1);
    assert_eq!(
        save_saved_filter_with(&t.db, &long, QUERY),
        Err(SavedFilterError::BadName)
    );
    assert_eq!(
        save_saved_filter_with(&t.db, "ok", "[1,2]"),
        Err(SavedFilterError::BadQuery)
    );
    assert_eq!(
        save_saved_filter_with(&t.db, "ok", "not json"),
        Err(SavedFilterError::BadQuery)
    );
    assert_eq!(table_count(&t.db), 0);
}
