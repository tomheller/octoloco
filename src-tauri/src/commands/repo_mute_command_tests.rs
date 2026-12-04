//! U32 (#189): typed repo mute commands set the flag and list a workspace's
//! repos with their mute state; both are exported in bindings.ts.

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
    let dir = std::env::temp_dir().join(format!("octoloco-u32-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("t.db")).unwrap();
    db.write(|c| {
        c.execute_batch(
            "INSERT INTO account (id, login) VALUES (1, 'tom');
             INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
             INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'api', 'acme/api');
             INSERT INTO repo (id, org_id, name, full_name) VALUES (2, 1, 'web', 'acme/web');
             INSERT INTO workspace (id, name) VALUES (1, 'work');
             INSERT INTO workspace_repo (workspace_id, repo_id) VALUES (1, 1), (1, 2);",
        )?;
        Ok(())
    })
    .unwrap();
    TempDb { db, dir }
}

fn is_muted(db: &Db, repo_id: i64) -> i64 {
    db.read(|c| {
        Ok(
            c.query_row("SELECT is_muted FROM repo WHERE id = ?1", [repo_id], |r| {
                r.get(0)
            })?,
        )
    })
    .unwrap()
}

#[test]
/// Clause 1: a typed command sets a repo's muted flag, persisted to repo.is_muted.
fn u32_c1_set_repo_muted_command_writes_is_muted() {
    let t = temp_db("set");
    set_repo_muted_with(&t.db, 2, true).unwrap();
    assert_eq!(is_muted(&t.db, 2), 1);
    assert_eq!(is_muted(&t.db, 1), 0);
    set_repo_muted_with(&t.db, 2, false).unwrap();
    assert_eq!(is_muted(&t.db, 2), 0);
    assert_eq!(
        set_repo_muted_with(&t.db, 99, true),
        Err(RepoMuteError::UnknownRepo)
    );
}

#[test]
/// Clause 2: a typed command lists a workspace's repos with their muted state.
fn u32_c2_list_workspace_repos_reports_muted_state() {
    let t = temp_db("list");
    set_repo_muted_with(&t.db, 1, true).unwrap();
    let repos = list_workspace_repos_with(&t.db, 1).unwrap();
    assert_eq!(
        repos,
        vec![
            WorkspaceRepo {
                repo_id: 1,
                full_name: "acme/api".into(),
                muted: true,
                ignored: false,
            },
            WorkspaceRepo {
                repo_id: 2,
                full_name: "acme/web".into(),
                muted: false,
                ignored: false,
            },
        ]
    );
    assert!(list_workspace_repos_with(&t.db, 42).unwrap().is_empty());
}

#[test]
/// Clause 3: both commands are exported in src/lib/bindings.ts.
fn u32_c3_both_commands_are_exported_in_bindings() {
    let path =
        std::env::temp_dir().join(format!("octoloco-u32-bindings-{}.ts", std::process::id()));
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
        assert!(bindings.contains("setRepoMuted:"));
        assert!(bindings.contains("listWorkspaceRepos:"));
        assert!(bindings.contains("export type RepoMuteError ="));
    }
    assert_eq!(fresh, committed, "run UPDATE_BINDINGS=1 cargo test");
}

// --- #260: list_workspace_repos reports each repo's ignored flag ---

fn ignored_of(db: &Db, repo_id: i32) -> bool {
    list_workspace_repos_with(db, 1)
        .unwrap()
        .into_iter()
        .find(|r| r.repo_id == repo_id)
        .unwrap()
        .ignored
}

#[test]
fn workspace_repos_ignored_is_true_for_an_ignored_repo() {
    let t = temp_db("ignored_true");
    t.db.set_repo_ignored(2, true).unwrap();
    assert!(ignored_of(&t.db, 2));
    assert!(!ignored_of(&t.db, 1));
}

#[test]
fn workspace_repos_ignored_is_false_for_a_repo_that_is_not_ignored() {
    let t = temp_db("ignored_false");
    assert!(!ignored_of(&t.db, 1));
    t.db.set_repo_ignored(1, true).unwrap();
    t.db.set_repo_ignored(1, false).unwrap();
    assert!(!ignored_of(&t.db, 1));
}
