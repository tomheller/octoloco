//! The Repos view's commands: the list with clone state, and Clone to
//! `<root>/<org>/<repo>` over a local bare remote.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::AtomicBool;

use super::*;

struct T {
    dir: PathBuf,
    root: PathBuf,
    remote: PathBuf,
    db: Db,
}
impl Drop for T {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn sh(dir: &std::path::Path, args: &[&str]) {
    let ok = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

fn setup(tag: &str) -> T {
    // Without Windows' \\?\ prefix: git reads that as a host name when it is a remote.
    let dir = crate::platform::plain_path(
        std::fs::canonicalize({
            let d =
                std::env::temp_dir().join(format!("octoloco-repos-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            d
        })
        .unwrap(),
    );
    let remote = dir.join("remote.git");
    sh(&dir, &["init", "-q", "--bare", "-b", "main", "remote.git"]);
    sh(&dir, &["init", "-q", "-b", "main", "seed"]);
    let seed = dir.join("seed");
    std::fs::write(seed.join("f"), "x").unwrap();
    sh(&seed, &["add", "."]);
    sh(
        &seed,
        &[
            "-c",
            "user.email=a@b",
            "-c",
            "user.name=t",
            "commit",
            "-q",
            "-m",
            "m",
        ],
    );
    sh(&seed, &["push", "-q", remote.to_str().unwrap(), "main"]);
    let root = dir.join("code");
    let db = Db::open(&dir.join("t.db")).unwrap();
    db.write(|c| {
        c.execute_batch(
            "INSERT INTO account (id, login) VALUES (1, 'me');
             INSERT INTO org (id, account_id, login, enabled) VALUES (1, 1, 'acme', 1), (2, 1, 'off', 0);
             INSERT INTO repo (id, org_id, name, full_name) VALUES
               (1, 1, 'api', 'acme/api'), (2, 1, 'web', 'acme/web'), (3, 2, 'hidden', 'off/hidden');
             UPDATE repo SET local_path = '/already/here' WHERE id = 2;",
        )?;
        c.execute("INSERT INTO setting (key, value) VALUES ('worktree_root', ?1)", [serde_json::to_string(root.to_str().unwrap()).unwrap()])?;
        Ok(())
    })
    .unwrap();
    T {
        dir,
        root,
        remote,
        db,
    }
}

#[test]
fn lists_repos_of_enabled_orgs_with_clone_state_and_target() {
    let t = setup("list");
    let repos = list_repos_with(&t.db).unwrap();
    assert_eq!(
        repos
            .iter()
            .map(|r| r.full_name.as_str())
            .collect::<Vec<_>>(),
        ["acme/api", "acme/web"]
    );
    assert_eq!(repos[0].local_path, None);
    assert_eq!(
        repos[0].clone_target,
        t.root.join("acme").join("api").to_string_lossy()
    );
    assert_eq!(repos[1].local_path.as_deref(), Some("/already/here"));
}

#[test]
fn clone_puts_the_repo_at_root_org_repo_records_it_and_reports_progress() {
    let t = setup("clone");
    let mut steps = Vec::new();
    let remote = t.remote.to_string_lossy().into_owned();
    let got = clone_repo_with(
        &t.db,
        1,
        &AtomicBool::new(false),
        |_| remote.clone(),
        |e| steps.push(e.step),
    )
    .unwrap();
    let want = t.root.join("acme").join("api");
    assert_eq!(PathBuf::from(&got), want);
    assert!(want.join(".git").exists());
    assert_eq!(steps.first(), Some(&CloneStep::Started));
    assert_eq!(steps.last(), Some(&CloneStep::Done));
    let after = list_repos_with(&t.db).unwrap();
    assert_eq!(after[0].local_path.as_deref(), Some(got.as_str()));
}

#[test]
fn cloning_twice_or_onto_a_taken_folder_is_refused() {
    let t = setup("twice");
    let remote = t.remote.to_string_lossy().into_owned();
    let url = |_: &str| remote.clone();
    clone_repo_with(&t.db, 1, &AtomicBool::new(false), url, |_| {}).unwrap();
    assert_eq!(
        clone_repo_with(&t.db, 1, &AtomicBool::new(false), url, |_| {}),
        Err(RepoCommandError::Exists)
    );
    // Repo 2 is already mapped.
    assert_eq!(
        clone_repo_with(&t.db, 2, &AtomicBool::new(false), url, |_| {}),
        Err(RepoCommandError::Exists)
    );
    // A stray folder at the target blocks it, and is left alone.
    std::fs::create_dir_all(t.root.join("acme").join("web")).unwrap();
    t.db.write(|c| Ok(c.execute("UPDATE repo SET local_path = NULL WHERE id = 2", [])?))
        .unwrap();
    assert_eq!(
        clone_repo_with(&t.db, 2, &AtomicBool::new(false), url, |_| {}),
        Err(RepoCommandError::Exists)
    );
    assert!(t.root.join("acme").join("web").exists());
}

#[test]
fn a_cancelled_or_failed_clone_leaves_no_folder_and_no_mapping() {
    let t = setup("cancel");
    let remote = t.remote.to_string_lossy().into_owned();
    let cancelled = clone_repo_with(&t.db, 1, &AtomicBool::new(true), |_| remote.clone(), |_| {});
    assert_eq!(cancelled, Err(RepoCommandError::Cancelled));
    let failed = clone_repo_with(
        &t.db,
        1,
        &AtomicBool::new(false),
        |_| "/no/such/repo".into(),
        |_| {},
    );
    assert_eq!(failed, Err(RepoCommandError::CloneNotFound));
    assert!(!t.root.join("acme").join("api").exists());
    assert_eq!(list_repos_with(&t.db).unwrap()[0].local_path, None);
}

#[test]
fn unknown_repos_and_odd_names_are_refused() {
    let t = setup("odd");
    assert_eq!(
        clone_repo_with(
            &t.db,
            99,
            &AtomicBool::new(false),
            |_| String::new(),
            |_| {}
        ),
        Err(RepoCommandError::UnknownRepo)
    );
    t.db.write(|c| Ok(c.execute("UPDATE repo SET name = '..' WHERE id = 1", [])?))
        .unwrap();
    assert_eq!(
        clone_repo_with(&t.db, 1, &AtomicBool::new(false), |_| String::new(), |_| {}),
        Err(RepoCommandError::InvalidName)
    );
}
