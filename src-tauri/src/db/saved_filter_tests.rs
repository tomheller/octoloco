//! U27 / U32: saved_filter table, repo.is_muted, and v_inbox muting.

use super::*;

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

fn seed(conn: &Connection) {
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'tom');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'r', 'acme/r');
         INSERT INTO pull_request (node_id, repo_id, number, title, url, author_login, state,
             created_at, remote_updated_at, summary_fetched_at)
           VALUES ('PR1', 1, 1, 't', 'u', 'tom', 'OPEN', 't', 't', 't');
         INSERT INTO pr_derived (pr_id, my_role, bucket, reason, computed_at)
           VALUES ('PR1', 'AUTHOR', 'NEEDS_ME', 'CI_FAILING', 't');",
    )
    .unwrap();
}

#[test]
fn migration_creates_saved_filter_table() {
    let conn = open_in_memory().unwrap();
    assert_eq!(
        count(
            &conn,
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='saved_filter'"
        ),
        1
    );
    conn.execute(
        "INSERT INTO saved_filter (name, query_json) VALUES ('mine', '{}')",
        [],
    )
    .unwrap();
    assert_eq!(count(&conn, "SELECT count(*) FROM saved_filter"), 1);
}

#[test]
fn repo_is_muted_defaults_to_zero() {
    let conn = open_in_memory().unwrap();
    seed(&conn);
    assert_eq!(count(&conn, "SELECT is_muted FROM repo WHERE id = 1"), 0);
}

#[test]
fn v_inbox_excludes_rows_of_muted_repos() {
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    let ids = |c: &mut Connection| inbox_ids_on_writer(c, "tom").unwrap();
    assert!(ids(&mut conn).contains(&"PR1".to_string()));
    conn.execute("UPDATE repo SET is_muted = 1 WHERE id = 1", [])
        .unwrap();
    assert!(!ids(&mut conn).contains(&"PR1".to_string()));
    assert_eq!(count(&conn, "SELECT count(*) FROM v_inbox"), 0);
}
