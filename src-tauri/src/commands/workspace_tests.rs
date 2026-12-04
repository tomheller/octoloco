//! U31 (#226): typed workspace commands list, create, rename and delete
//! through the data queries; `create_workspace` is exported in bindings.ts.

use super::*;
use std::path::PathBuf;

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
    let dir = std::env::temp_dir().join(format!("octoloco-u31-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("t.db")).unwrap();
    TempDb { db, dir }
}

fn names(db: &Db) -> Vec<String> {
    list_workspaces_with(db)
        .unwrap()
        .into_iter()
        .map(|w| w.name)
        .collect()
}

#[test]
fn create_then_list_returns_the_workspace() {
    let t = temp_db("create");
    assert!(names(&t.db).is_empty());
    let id = create_workspace_with(&t.db, "  Platform ").unwrap();
    let all = list_workspaces_with(&t.db).unwrap();
    assert_eq!(
        all,
        [Workspace {
            id,
            name: "Platform".into()
        }]
    );
}

#[test]
fn rename_changes_the_name_and_unknown_ids_are_refused() {
    let t = temp_db("rename");
    let id = create_workspace_with(&t.db, "Platform").unwrap();
    rename_workspace_with(&t.db, id, "Infra").unwrap();
    assert_eq!(names(&t.db), ["Infra"]);
    assert_eq!(
        rename_workspace_with(&t.db, 999, "X"),
        Err(WorkspaceError::UnknownWorkspace)
    );
}

#[test]
fn delete_removes_the_workspace_and_unknown_ids_are_refused() {
    let t = temp_db("delete");
    let keep = create_workspace_with(&t.db, "Keep").unwrap();
    let id = create_workspace_with(&t.db, "Platform").unwrap();
    delete_workspace_with(&t.db, id).unwrap();
    assert_eq!(
        list_workspaces_with(&t.db)
            .unwrap()
            .iter()
            .map(|w| w.id)
            .collect::<Vec<_>>(),
        [keep]
    );
    assert_eq!(
        delete_workspace_with(&t.db, id),
        Err(WorkspaceError::UnknownWorkspace)
    );
}

#[test]
fn bad_and_duplicate_names_are_invalid_name() {
    let t = temp_db("names");
    create_workspace_with(&t.db, "Platform").unwrap();
    assert_eq!(
        create_workspace_with(&t.db, "   "),
        Err(WorkspaceError::InvalidName)
    );
    assert_eq!(
        create_workspace_with(&t.db, "Platform"),
        Err(WorkspaceError::InvalidName)
    );
    let id = create_workspace_with(&t.db, "Other").unwrap();
    assert_eq!(
        rename_workspace_with(&t.db, id, "Platform"),
        Err(WorkspaceError::InvalidName)
    );
    assert_eq!(names(&t.db).len(), 2);
}

#[test]
fn bindings_export_the_workspace_commands() {
    let path =
        std::env::temp_dir().join(format!("octoloco-u31-bindings-{}.ts", std::process::id()));
    crate::ipc_builder()
        .export(specta_typescript::Typescript::default(), &path)
        .expect("export bindings");
    let fresh = std::fs::read_to_string(&path).expect("read fresh bindings");
    let _ = std::fs::remove_file(&path);
    let committed = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(crate::BINDINGS_PATH),
    )
    .expect("read committed bindings");
    for bindings in [&fresh, &committed] {
        assert!(bindings.contains("createWorkspace:"));
        assert!(bindings.contains("\"create_workspace\""));
        assert!(bindings.contains("listWorkspaces:"));
        assert!(bindings.contains("renameWorkspace:"));
        assert!(bindings.contains("deleteWorkspace:"));
        assert!(bindings.contains("export type WorkspaceError ="));
    }
    assert_eq!(fresh, committed, "run UPDATE_BINDINGS=1 cargo test");
}
