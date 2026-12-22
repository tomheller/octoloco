//! W3 (#224): scan_clones counts matched/unmatched repos; set_repo_local_path
//! stores a directory only if its git remote matches the repo. Real git on
//! temp repositories.

use super::*;
use std::path::PathBuf;

fn env() -> Vec<(OsString, OsString)> {
    [
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
        ("GIT_CONFIG_NOSYSTEM", "1"),
    ]
    .into_iter()
    .map(|(k, v)| (k.into(), v.into()))
    .collect()
}

fn git_repo(dir: &Path, remote: &str) {
    std::fs::create_dir_all(dir).unwrap();
    for args in [vec!["init", "-q"], vec!["remote", "add", "origin", remote]] {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(&args)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .envs(env())
            .output()
            .unwrap();
        assert!(out.status.success());
    }
}

struct Fx {
    db: Db,
    dir: PathBuf,
}

impl Drop for Fx {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn fx(tag: &str) -> Fx {
    let dir = std::env::temp_dir().join(format!("octoloco-w3c-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = crate::platform::plain_path(dir.canonicalize().unwrap());
    let db = Db::open(&dir.join("t.db")).unwrap();
    db.write(|c| {
        c.execute_batch(
            "INSERT INTO account (id, login) VALUES (1, 'tom');
             INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
             INSERT INTO repo (id, org_id, name, full_name) VALUES
               (1, 1, 'api', 'acme/api'), (2, 1, 'web', 'acme/web'),
               (3, 1, 'cli', 'acme/cli');",
        )?;
        Ok(())
    })
    .unwrap();
    Fx { db, dir }
}

fn local_path(db: &Db, id: i64) -> Option<String> {
    db.read(|c| {
        Ok(
            c.query_row("SELECT local_path FROM repo WHERE id = ?1", [id], |r| {
                r.get(0)
            })?,
        )
    })
    .unwrap()
}

#[test]
/// Clause 1: scan_clones returns matched and unmatched repo counts.
fn scan_clones_returns_matched_and_unmatched_counts() {
    let f = fx("scan");
    let root = f.dir.join("src");
    git_repo(&root.join("api"), "https://github.com/acme/api.git");
    git_repo(&root.join("web"), "git@github.com:acme/web.git");
    git_repo(&root.join("other"), "https://github.com/else/where.git");
    let root_s = root.to_str().unwrap().to_string();
    f.db.write(|c| {
        c.execute("INSERT INTO clone_root (path) VALUES (?1)", [&root_s])?;
        Ok(())
    })
    .unwrap();
    let got = scan_clones_with(&f.db, &env()).unwrap();
    assert_eq!((got.matched, got.unmatched), (2, 1));
    assert_eq!(got.git_folders, 3);
    assert_eq!(got.not_listed, ["else/where"]);
    assert_eq!(got.unreadable, 0);
    assert!(local_path(&f.db, 1).is_some());
    assert!(local_path(&f.db, 3).is_none());
}

#[test]
/// Clause 1: with no stored roots every repo is unmatched.
fn scan_clones_without_roots_counts_all_unmatched() {
    let f = fx("noroots");
    let got = scan_clones_with(&f.db, &env()).unwrap();
    assert_eq!((got.matched, got.unmatched), (0, 3));
}

#[test]
/// Clause 2: a directory whose remote matches the repo is stored.
fn set_repo_local_path_stores_matching_directory() {
    let f = fx("ok");
    let d = f.dir.join("mine");
    git_repo(&d, "https://github.com/Acme/API");
    set_repo_local_path_with(&f.db, 1, d.to_str().unwrap(), &env()).unwrap();
    assert_eq!(local_path(&f.db, 1), Some(d.to_str().unwrap().to_string()));
}

#[test]
/// Clause 2: a directory whose remote names another repo is refused and nothing is stored.
fn set_repo_local_path_rejects_remote_mismatch() {
    let f = fx("bad");
    let d = f.dir.join("mine");
    git_repo(&d, "https://github.com/acme/web.git");
    let err = set_repo_local_path_with(&f.db, 1, d.to_str().unwrap(), &env()).unwrap_err();
    assert_eq!(err, ClonesError::RemoteMismatch);
    assert_eq!(local_path(&f.db, 1), None);
}

#[test]
/// Clause 2: a non-git directory, a missing path and an unknown repo are refused.
fn set_repo_local_path_rejects_non_clone_missing_and_unknown() {
    let f = fx("edge");
    let plain = f.dir.join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    for p in [plain.to_str().unwrap(), "/nonexistent/octoloco-x"] {
        assert_eq!(
            set_repo_local_path_with(&f.db, 1, p, &env()),
            Err(ClonesError::RemoteMismatch)
        );
    }
    assert_eq!(
        set_repo_local_path_with(&f.db, 99, plain.to_str().unwrap(), &env()),
        Err(ClonesError::UnknownRepo)
    );
}

#[test]
/// The commands are registered and exported in bindings.ts.
fn clone_commands_are_exported_in_bindings() {
    let committed = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(crate::BINDINGS_PATH),
    )
    .unwrap();
    for name in ["scanClones", "setRepoLocalPath"] {
        assert!(committed.contains(name), "{name} missing");
    }
}

// --- W15: clones already on disk are found, and vanished ones forgotten ---

#[test]
fn w15_a_clone_in_the_code_root_is_found_without_being_a_clone_root() {
    let f = fx("code-root");
    let code = f.dir.join("code");
    git_repo(&code.join("acme/api"), "git@github.com:acme/api.git");
    git_repo(&code.join("acme/web"), "https://github.com/Acme/Web.git");
    assert_eq!(local_path(&f.db, 1), None);
    f.db.write(|c| {
        let r = clone_scan::scan_clone_roots_with(
            c,
            std::slice::from_ref(&code),
            &["acme".into()],
            &env(),
        )?;
        assert_eq!(r.updated, 2);
        Ok(())
    })
    .unwrap();
    let want = crate::platform::plain_path(code.join("acme/api").canonicalize().unwrap());
    assert_eq!(local_path(&f.db, 1).as_deref(), want.to_str());
    assert!(local_path(&f.db, 2).is_some());
    assert_eq!(
        local_path(&f.db, 3),
        None,
        "a repo with no folder stays uncloned"
    );
}

#[test]
fn w15_a_deleted_clone_is_no_longer_shown_as_cloned_and_returns_when_restored() {
    let f = fx("vanish");
    let code = f.dir.join("code");
    git_repo(&code.join("acme/api"), "git@github.com:acme/api.git");
    let scan = |db: &Db| {
        db.write(|c| {
            clone_scan::scan_clone_roots_with(
                c,
                std::slice::from_ref(&code),
                &["acme".into()],
                &env(),
            )?;
            Ok(())
        })
        .unwrap();
    };
    scan(&f.db);
    assert!(local_path(&f.db, 1).is_some());
    std::fs::remove_dir_all(code.join("acme/api")).unwrap();
    scan(&f.db);
    assert_eq!(local_path(&f.db, 1), None);
    git_repo(&code.join("acme/api"), "git@github.com:acme/api.git");
    scan(&f.db);
    assert!(local_path(&f.db, 1).is_some());
}

#[test]
fn w15_the_summary_explains_a_scan_that_found_nothing() {
    let f = fx("explain");
    let code = f.dir.join("code");
    // On disk but not one of the app's repos; a remote that is not GitHub; a broken clone.
    git_repo(
        &code.join("other/unlisted"),
        "git@github.com:other/unlisted.git",
    );
    git_repo(
        &code.join("acme/elsewhere"),
        "https://me:secret@git.example.com/acme/elsewhere.git",
    );
    std::fs::create_dir_all(code.join("broken")).unwrap();
    std::fs::write(code.join("broken/.git"), "gitdir: /nowhere\n").unwrap();
    f.db.write(|c| {
        c.execute(
            "INSERT INTO clone_root (path) VALUES (?1)",
            [code.to_str().unwrap()],
        )?;
        Ok(())
    })
    .unwrap();
    let got = scan_clones_with(&f.db, &env()).unwrap();
    assert_eq!(got.matched, 0);
    assert_eq!(got.git_folders, 3);
    assert_eq!(got.unreadable, 1);
    assert!(got.first_error.is_some());
    assert_eq!(got.not_listed, ["other/unlisted"]);
    assert_eq!(
        got.other_remotes,
        ["https://git.example.com/acme/elsewhere.git"]
    );
    let all = format!("{got:?}");
    assert!(!all.contains("secret") && !all.contains("me:"), "{all}");
}

#[test]
fn w15_the_code_root_is_only_searched_in_enabled_org_folders() {
    let f = fx("only-enabled");
    let code = f.dir.join("code");
    git_repo(&code.join("acme/api"), "git@github.com:acme/api.git");
    git_repo(
        &code.join("other/unlisted"),
        "git@github.com:other/unlisted.git",
    );
    git_repo(&code.join("loose"), "git@github.com:acme/web.git");
    git_repo(&code.join("misc/deep"), "git@github.com:acme/cli.git");
    f.db.write(|c| {
        let r = clone_scan::scan_clone_roots_with(
            c,
            std::slice::from_ref(&code),
            &["ACME".into()],
            &env(),
        )?;
        // acme/api (in the org folder) and acme/web (directly in the root) are found;
        // the other org's folder and an unrelated folder are never entered.
        assert_eq!(r.clones, 2);
        assert_eq!(r.found.keys().collect::<Vec<_>>(), ["acme/api", "acme/web"]);
        Ok(())
    })
    .unwrap();
    assert!(local_path(&f.db, 1).is_some() && local_path(&f.db, 2).is_some());
    assert_eq!(local_path(&f.db, 3), None);
}

#[test]
fn w15_with_no_enabled_org_only_clones_directly_in_the_root_count() {
    let f = fx("no-orgs");
    let code = f.dir.join("code");
    git_repo(&code.join("acme/api"), "git@github.com:acme/api.git");
    git_repo(&code.join("web"), "git@github.com:acme/web.git");
    f.db.write(|c| {
        let r = clone_scan::scan_clone_roots_with(c, std::slice::from_ref(&code), &[], &env())?;
        assert_eq!(r.found.keys().collect::<Vec<_>>(), ["acme/web"]);
        Ok(())
    })
    .unwrap();
}

#[test]
fn w15_the_summary_names_the_folders_it_did_not_enter_and_the_unreadable_clone() {
    let f = fx("skipped");
    let code = f.dir.join("code");
    git_repo(&code.join("acme/api"), "git@github.com:acme/api.git");
    std::fs::create_dir_all(code.join("work/inner")).unwrap();
    std::fs::create_dir_all(code.join("tmp")).unwrap();
    std::fs::create_dir_all(code.join("stray")).unwrap();
    std::fs::write(code.join("stray/.git"), "gitdir: /nowhere\n").unwrap();
    f.db.write(|c| {
        let r = clone_scan::scan_clone_roots_with(
            c,
            std::slice::from_ref(&code),
            &["acme".into()],
            &env(),
        )?;
        assert_eq!(r.skipped_dirs, ["tmp", "work"]);
        assert_eq!(r.unreadable, 1);
        let why = r.first_error.unwrap();
        assert!(why.contains("stray"), "the message names the folder: {why}");
        Ok(())
    })
    .unwrap();
}

#[test]
fn w15_a_code_root_that_has_its_own_dot_git_is_still_searched() {
    let f = fx("root-dotgit");
    let code = f.dir.join("code");
    git_repo(&code.join("acme/api"), "git@github.com:acme/api.git");
    // The root itself carries a `.git` that is no repository.
    std::fs::write(code.join(".git"), "gitdir: /nowhere\n").unwrap();
    f.db.write(|c| {
        let r = clone_scan::scan_clone_roots_with(
            c,
            std::slice::from_ref(&code),
            &["acme".into()],
            &env(),
        )?;
        assert_eq!(r.clones, 1, "the root is not counted as a clone");
        assert_eq!(r.unreadable, 0);
        assert_eq!(r.found.keys().collect::<Vec<_>>(), ["acme/api"]);
        Ok(())
    })
    .unwrap();
    assert!(local_path(&f.db, 1).is_some());
}
