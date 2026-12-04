//! U31: workspace create, rename, delete and list.

use super::workspace_crud::{
    create_workspace, delete_workspace, list_workspaces, rename_workspace,
};
use super::*;

/// U31 clause 1: create returns an id and list returns it.
#[test]
fn workspace_crud_create_then_list() {
    let mut conn = open_in_memory().unwrap();
    let id = create_workspace(&mut conn, "Platform").unwrap();
    let rows = list_workspaces(&conn).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, id);
    assert_eq!(rows[0].name, "Platform");
}

#[test]
fn workspace_crud_refuses_bad_and_duplicate_names() {
    let mut conn = open_in_memory().unwrap();
    create_workspace(&mut conn, "Platform").unwrap();
    assert!(matches!(
        create_workspace(&mut conn, "   "),
        Err(DbError::InvalidWorkspace { .. })
    ));
    assert!(matches!(
        create_workspace(&mut conn, "Platform"),
        Err(DbError::InvalidWorkspace { .. })
    ));
    assert_eq!(list_workspaces(&conn).unwrap().len(), 1);
}

/// U31 clause 2: rename changes the name.
#[test]
fn workspace_crud_rename_changes_the_name() {
    let mut conn = open_in_memory().unwrap();
    let id = create_workspace(&mut conn, "Platform").unwrap();
    rename_workspace(&mut conn, id, "Infra").unwrap();
    let rows = list_workspaces(&conn).unwrap();
    assert_eq!(rows[0].name, "Infra");
    assert!(matches!(
        rename_workspace(&mut conn, 99, "X"),
        Err(DbError::UnknownWorkspace(99))
    ));
}

/// U31 clause 2: delete removes the workspace and its workspace_repo rows.
#[test]
fn workspace_crud_delete_removes_workspace_and_repo_rows() {
    let mut conn = open_in_memory().unwrap();
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'tom');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'api', 'acme/api');",
    )
    .unwrap();
    let keep = create_workspace(&mut conn, "Keep").unwrap();
    let id = create_workspace(&mut conn, "Platform").unwrap();
    conn.execute(
        "INSERT INTO workspace_repo (workspace_id, repo_id) VALUES (?1, 1), (?2, 1)",
        [id, keep],
    )
    .unwrap();
    delete_workspace(&mut conn, id).unwrap();
    let rows = list_workspaces(&conn).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, keep);
    let left: i64 = conn
        .query_row(
            "SELECT count(*) FROM workspace_repo WHERE workspace_id = ?1",
            [id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(left, 0);
    let kept: i64 = conn
        .query_row("SELECT count(*) FROM workspace_repo", [], |r| r.get(0))
        .unwrap();
    assert_eq!(kept, 1);
    let repos: i64 = conn
        .query_row("SELECT count(*) FROM repo", [], |r| r.get(0))
        .unwrap();
    assert_eq!(repos, 1);
    assert!(matches!(
        delete_workspace(&mut conn, id),
        Err(DbError::UnknownWorkspace(_))
    ));
}
