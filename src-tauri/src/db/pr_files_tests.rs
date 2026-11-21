//! U9: pr_file storage round-trips, replaces atomically, and stays separate.

use super::*;
use crate::db::open_in_memory;

fn file(path: &str, a: u32, d: u32, status: &str) -> PrFileRow {
    PrFileRow {
        path: path.into(),
        additions: a,
        deletions: d,
        status: status.into(),
    }
}

fn seed(conn: &Connection) {
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'alice');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'r', 'acme/r');
         INSERT INTO pull_request (node_id, repo_id, number, title, url, state, created_at,
             remote_updated_at, summary_fetched_at)
           VALUES ('PR1', 1, 1, 'one', 'u', 'OPEN', 't', 't', 't'),
                  ('PR2', 1, 2, 'two', 'u', 'OPEN', 't', 't', 't');
         INSERT INTO pr_local_state (pr_id, disposition, pinned, note)
           VALUES ('PR1', 'DONE', 1, 'keep me');",
    )
    .unwrap();
}

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn migration_creates_pr_file_keyed_by_pr_and_path() {
    let conn = open_in_memory().unwrap();
    let cols: Vec<(String, i64)> = conn
        .prepare("SELECT name, pk FROM pragma_table_info('pr_file') ORDER BY cid")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        cols,
        vec![
            ("pr_id".into(), 1),
            ("path".into(), 2),
            ("additions".into(), 0),
            ("deletions".into(), 0),
            ("status".into(), 0),
        ]
    );
}

#[test]
fn store_then_load_round_trips_ordered_by_path() {
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    let files = vec![
        file("src/z.rs", 1, 0, "added"),
        file("README.md", 2, 3, "modified"),
        file("old.txt", 0, 9, "removed"),
        file("b/new.rs", 0, 0, "renamed"),
        file("c.rs", 4, 4, "copied"),
        file("a.bin", 0, 0, "changed"),
    ];
    store_pr_files(&mut conn, "PR1", &files).unwrap();
    let mut want = files.clone();
    want.sort_by(|a, b| a.path.cmp(&b.path));
    assert_eq!(load_pr_files(&conn, "PR1").unwrap(), want);
    assert!(load_pr_files(&conn, "PR2").unwrap().is_empty());
}

#[test]
fn second_store_with_fewer_files_removes_old_rows() {
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    store_pr_files(
        &mut conn,
        "PR1",
        &[file("a", 1, 1, "added"), file("b", 1, 1, "added")],
    )
    .unwrap();
    store_pr_files(&mut conn, "PR2", &[file("x", 1, 1, "added")]).unwrap();
    store_pr_files(&mut conn, "PR1", &[file("b", 5, 6, "modified")]).unwrap();
    assert_eq!(
        load_pr_files(&conn, "PR1").unwrap(),
        vec![file("b", 5, 6, "modified")]
    );
    assert_eq!(load_pr_files(&conn, "PR2").unwrap().len(), 1);
    store_pr_files(&mut conn, "PR1", &[]).unwrap();
    assert!(load_pr_files(&conn, "PR1").unwrap().is_empty());
}

#[test]
fn refused_store_leaves_previous_rows_intact() {
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    let keep = vec![file("keep", 1, 2, "modified")];
    store_pr_files(&mut conn, "PR1", &keep).unwrap();
    let good = file("new", 1, 1, "added");
    let long = "p".repeat(MAX_PATH_LEN + 1);
    for (bad, field) in [
        (file("x", 1, 1, "weird"), "status"),
        (file("", 1, 1, "added"), "path"),
        (file(&long, 1, 1, "added"), "path"),
        (file("a\0b", 1, 1, "added"), "path"),
        (file("new", 9, 9, "added"), "path"),
    ] {
        let err = store_pr_files(&mut conn, "PR1", &[good.clone(), bad]).unwrap_err();
        assert!(
            matches!(&err, DbError::InvalidPrFile { field: f, .. } if *f == field),
            "{err:?}"
        );
        assert_eq!(load_pr_files(&conn, "PR1").unwrap(), keep);
    }
    assert!(matches!(
        store_pr_files(&mut conn, "bad id", std::slice::from_ref(&good)),
        Err(DbError::InvalidPrFile { field: "pr_id", .. })
    ));
    assert!(matches!(
        store_pr_files(&mut conn, "NOPE", &[good]),
        Err(DbError::UnknownPr(_))
    ));
    assert_eq!(count(&conn, "SELECT count(*) FROM pr_file"), 1);
    assert_eq!(load_pr_files(&conn, "PR1").unwrap(), keep);
}

#[test]
fn store_touches_no_local_state_or_pull_request_row() {
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    let snap = |c: &Connection| -> (String, String) {
        let l: String = c
            .query_row(
                "SELECT group_concat(pr_id||disposition||pinned||ifnull(note,''),'|')
                 FROM pr_local_state",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let p: String = c
            .query_row(
                "SELECT group_concat(node_id||title||state||remote_updated_at||
                   ifnull(additions,'')||ifnull(deletions,'')||ifnull(changed_files,''),'|')
                 FROM pull_request",
                [],
                |r| r.get(0),
            )
            .unwrap();
        (l, p)
    };
    let before = snap(&conn);
    store_pr_files(&mut conn, "PR1", &[file("a", 1, 1, "added")]).unwrap();
    store_pr_files(&mut conn, "PR1", &[file("b", 2, 2, "removed")]).unwrap();
    assert_eq!(snap(&conn), before);
    assert_eq!(count(&conn, "SELECT count(*) FROM pr_local_state"), 1);
}

#[test]
fn deleting_the_pull_request_cascades_its_files() {
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    store_pr_files(&mut conn, "PR1", &[file("a", 1, 1, "added")]).unwrap();
    store_pr_files(&mut conn, "PR2", &[file("x", 1, 1, "added")]).unwrap();
    conn.execute("DELETE FROM pull_request WHERE node_id = 'PR1'", [])
        .unwrap();
    assert!(load_pr_files(&conn, "PR1").unwrap().is_empty());
    assert_eq!(load_pr_files(&conn, "PR2").unwrap().len(), 1);
}

#[test]
fn store_in_commits_and_rolls_back_with_the_callers_transaction() {
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    let keep = vec![file("keep", 1, 2, "modified")];
    store_pr_files(&mut conn, "PR1", &keep).unwrap();

    // Dropped transaction: the files and the other write both roll back.
    {
        let tx = conn.transaction().unwrap();
        store_pr_files_in(&tx, "PR1", &[file("gone", 9, 9, "added")]).unwrap();
        tx.execute(
            "UPDATE pull_request SET title = 'changed' WHERE node_id = 'PR1'",
            [],
        )
        .unwrap();
    }
    assert_eq!(load_pr_files(&conn, "PR1").unwrap(), keep);
    let title: String = conn
        .query_row(
            "SELECT title FROM pull_request WHERE node_id='PR1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(title, "one");

    // Committed transaction: both land together.
    let new = vec![file("a", 1, 1, "added"), file("b", 2, 2, "removed")];
    let tx = conn.transaction().unwrap();
    store_pr_files_in(&tx, "PR1", &new).unwrap();
    tx.execute(
        "UPDATE pull_request SET title = 'changed' WHERE node_id = 'PR1'",
        [],
    )
    .unwrap();
    tx.commit().unwrap();
    assert_eq!(load_pr_files(&conn, "PR1").unwrap(), new);
    let title: String = conn
        .query_row(
            "SELECT title FROM pull_request WHERE node_id='PR1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(title, "changed");
}

#[test]
fn store_in_refuses_like_store_and_writes_nothing() {
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    let keep = vec![file("keep", 1, 2, "modified")];
    store_pr_files(&mut conn, "PR1", &keep).unwrap();
    assert!(matches!(
        store_pr_files_in(&conn, "PR1", &[file("x", 1, 1, "weird")]),
        Err(DbError::InvalidPrFile {
            field: "status",
            ..
        })
    ));
    assert!(matches!(
        store_pr_files_in(&conn, "bad id", &[]),
        Err(DbError::InvalidPrFile { field: "pr_id", .. })
    ));
    assert!(matches!(
        store_pr_files_in(&conn, "NOPE", &[file("x", 1, 1, "added")]),
        Err(DbError::UnknownPr(_))
    ));
    assert_eq!(load_pr_files(&conn, "PR1").unwrap(), keep);
}

#[test]
fn set_total_sets_only_changed_files() {
    let conn = open_in_memory().unwrap();
    seed(&conn);
    let row = |c: &Connection| -> String {
        c.query_row(
            "SELECT group_concat(node_id||title||state||remote_updated_at||
               ifnull(additions,'')||ifnull(deletions,''),'|') FROM pull_request",
            [],
            |r| r.get(0),
        )
        .unwrap()
    };
    let total = |c: &Connection, pr: &str| -> Option<i64> {
        c.query_row(
            "SELECT changed_files FROM pull_request WHERE node_id = ?1",
            [pr],
            |r| r.get(0),
        )
        .unwrap()
    };
    let before = row(&conn);
    set_pr_files_total(&conn, "PR1", 250).unwrap();
    assert_eq!(total(&conn, "PR1"), Some(250));
    assert_eq!(total(&conn, "PR2"), None);
    assert_eq!(row(&conn), before);
    set_pr_files_total(&conn, "PR1", 7).unwrap();
    assert_eq!(total(&conn, "PR1"), Some(7));
}

#[test]
fn set_total_refuses_bad_pr_id_and_ignores_unknown_pr() {
    let conn = open_in_memory().unwrap();
    seed(&conn);
    assert!(matches!(
        set_pr_files_total(&conn, "bad id", 1),
        Err(DbError::InvalidPrFile { field: "pr_id", .. })
    ));
    assert!(matches!(
        set_pr_files_total(&conn, "PR1", u64::MAX),
        Err(DbError::InvalidPrFile { field: "total", .. })
    ));
    set_pr_files_total(&conn, "NOPE", 5).unwrap();
    let n: i64 = conn
        .query_row(
            "SELECT count(*) FROM pull_request WHERE changed_files IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 0);
}
