//! Setting and clearing a repo's `is_ignored` flag.

use super::repo_ignore::{list_ignored_repos, set_repo_ignored};
use super::*;

fn seed(conn: &Connection) {
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'tom');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'api', 'acme/api');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (2, 1, 'web', 'acme/web');
         INSERT INTO pr_local_state (pr_id, disposition, pinned, note)
           VALUES ('PR_1', 'DONE', 1, 'keep me');",
    )
    .unwrap();
}

/// Clause 1: setting the flag lists the repo.
#[test]
fn repo_ignore_set_lists_the_repo() {
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    assert!(list_ignored_repos(&conn).unwrap().is_empty());
    set_repo_ignored(&mut conn, 2, true).unwrap();
    let rows = list_ignored_repos(&conn).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].repo_id, 2);
    assert_eq!(rows[0].full_name, "acme/web");
}

/// Clause 2: clearing the flag removes the repo from the list.
#[test]
fn repo_ignore_clear_removes_the_repo() {
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    set_repo_ignored(&mut conn, 1, true).unwrap();
    set_repo_ignored(&mut conn, 2, true).unwrap();
    set_repo_ignored(&mut conn, 1, false).unwrap();
    let rows = list_ignored_repos(&conn).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].repo_id, 2);
}

/// Clause 3: changing the flag never alters pr_local_state.
#[test]
fn repo_ignore_never_alters_pr_local_state() {
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    let dump = |c: &Connection| -> String {
        c.query_row(
            "SELECT json_group_array(json_array(pr_id, disposition, pinned, done_at,
                snoozed_until, handled_until, last_viewed_at, last_viewed_sha, note))
             FROM pr_local_state",
            [],
            |r| r.get(0),
        )
        .unwrap()
    };
    let before = dump(&conn);
    set_repo_ignored(&mut conn, 1, true).unwrap();
    assert_eq!(dump(&conn), before);
    set_repo_ignored(&mut conn, 1, false).unwrap();
    assert_eq!(dump(&conn), before);
}

#[test]
fn repo_ignore_unknown_repo_is_refused_and_changes_nothing() {
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    let err = set_repo_ignored(&mut conn, 99, true).unwrap_err();
    assert!(matches!(err, DbError::UnknownRepoId(99)));
    assert!(list_ignored_repos(&conn).unwrap().is_empty());
}
