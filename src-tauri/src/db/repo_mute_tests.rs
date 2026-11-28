//! U32: muting a repo writes `repo.is_muted`, and reading a workspace
//! returns the stored mute.

use super::repo_mute::{set_repo_muted, workspace_repos};
use super::*;

fn seed(conn: &Connection) {
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'tom');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'api', 'acme/api');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (2, 1, 'web', 'acme/web');
         INSERT INTO workspace (id, name) VALUES (1, 'work');
         INSERT INTO workspace_repo (workspace_id, repo_id) VALUES (1, 1), (1, 2);",
    )
    .unwrap();
}

/// U32 clause 1: muting a repo writes repo.is_muted.
#[test]
fn muting_a_repo_writes_is_muted() {
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    set_repo_muted(&mut conn, 2, true).unwrap();
    let v: i64 = conn
        .query_row("SELECT is_muted FROM repo WHERE id = 2", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, 1);
    let untouched: i64 = conn
        .query_row("SELECT is_muted FROM repo WHERE id = 1", [], |r| r.get(0))
        .unwrap();
    assert_eq!(untouched, 0);
    set_repo_muted(&mut conn, 2, false).unwrap();
    let v: i64 = conn
        .query_row("SELECT is_muted FROM repo WHERE id = 2", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, 0);
}

#[test]
fn muting_an_unknown_repo_is_refused_and_changes_nothing() {
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    let err = set_repo_muted(&mut conn, 99, true).unwrap_err();
    assert!(matches!(err, DbError::UnknownRepoId(99)));
    let muted: i64 = conn
        .query_row("SELECT count(*) FROM repo WHERE is_muted = 1", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(muted, 0);
}

/// U32 clause 2: reading a workspace returns the stored mute.
#[test]
fn reading_a_workspace_returns_the_stored_mute() {
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    set_repo_muted(&mut conn, 1, true).unwrap();
    let rows = workspace_repos(&conn, 1).unwrap();
    assert_eq!(
        rows,
        vec![
            repo_mute::WorkspaceRepoRow {
                repo_id: 1,
                full_name: "acme/api".into(),
                is_muted: true,
            },
            repo_mute::WorkspaceRepoRow {
                repo_id: 2,
                full_name: "acme/web".into(),
                is_muted: false,
            },
        ]
    );
    assert!(workspace_repos(&conn, 42).unwrap().is_empty());
}
