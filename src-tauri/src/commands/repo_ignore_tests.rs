//! S16 (#243): `set_repo_ignored` stores the flag through the writer and is
//! exported in bindings.ts.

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
    let dir = std::env::temp_dir().join(format!("octoloco-s16-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("t.db")).unwrap();
    db.write(|c| {
        c.execute_batch(
            "INSERT INTO account (id, login) VALUES (1, 'tom');
             INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
             INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'api', 'acme/api');
             INSERT INTO repo (id, org_id, name, full_name) VALUES (2, 1, 'web', 'acme/web');",
        )?;
        Ok(())
    })
    .unwrap();
    TempDb { db, dir }
}

fn ignored_ids(db: &Db) -> Vec<i64> {
    db.list_ignored_repos()
        .unwrap()
        .into_iter()
        .map(|r| r.repo_id)
        .collect()
}

#[test]
fn set_repo_ignored_stores_and_clears_the_flag_through_the_writer() {
    let t = temp_db("set");
    set_repo_ignored_with(&t.db, 2, true).unwrap();
    assert_eq!(ignored_ids(&t.db), [2]);
    set_repo_ignored_with(&t.db, 2, false).unwrap();
    assert!(ignored_ids(&t.db).is_empty());
}

#[test]
fn set_repo_ignored_refuses_an_unknown_repo() {
    let t = temp_db("unknown");
    assert_eq!(
        set_repo_ignored_with(&t.db, 99, true),
        Err(RepoIgnoreError::UnknownRepo)
    );
    assert!(ignored_ids(&t.db).is_empty());
}

#[test]
fn set_repo_ignored_is_exported_in_bindings() {
    let path =
        std::env::temp_dir().join(format!("octoloco-s16-bindings-{}.ts", std::process::id()));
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
        assert!(bindings.contains("setRepoIgnored:"));
        assert!(bindings.contains("\"set_repo_ignored\""));
        assert!(bindings.contains("export type RepoIgnoreError ="));
    }
    assert_eq!(fresh, committed, "run UPDATE_BINDINGS=1 cargo test");
}
