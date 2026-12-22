//! W5 (#86): on startup the `worktree` rows reconcile with `git worktree
//! list --porcelain`, proved on temp repos and on porcelain samples.

use std::path::PathBuf;

use super::open_worktree::open_in_worktree;
use super::reconcile::{
    Listed, ReconcileReport, adopt_worktrees, linked_worktrees, mapped_clones, parse_porcelain,
    reconcile_worktrees,
};
use super::test_repo::{Fixture, PR_ID, sh_git};

const NOW: &str = "2026-11-20T06:00:00Z";
const BOOT: &str = "2026-11-21T08:00:00Z";

fn report(kept: usize, removed: usize, revived: usize) -> ReconcileReport {
    ReconcileReport {
        kept,
        removed,
        revived,
        failed: Vec::new(),
    }
}

// --- W5 clause 1 (#86): the porcelain listing parses into typed entries ---

#[test]
fn w5_c1_parses_every_porcelain_record_kind() {
    let text = "worktree /src/app\nHEAD 1111111111111111111111111111111111111111\nbranch refs/heads/main\n\n\
                worktree /w/app/pr-7\nHEAD 2222222222222222222222222222222222222222\nbranch refs/heads/octoloco/pr-7\nlocked reason here\n\n\
                worktree /w/app/detached\nHEAD 3333333333333333333333333333333333333333\ndetached\n\n\
                worktree /w/app/gone\nHEAD 4444444444444444444444444444444444444444\nbranch refs/heads/x\nprunable gitdir file points to non-existent location\n\n\
                worktree /srv/bare.git\nbare\n";
    let got = parse_porcelain(text);
    let l = |p: &str, h: Option<&str>, b: Option<&str>, bare: bool, prunable: bool| Listed {
        path: PathBuf::from(p),
        head: h.map(|s| s.repeat(40)),
        branch: b.map(String::from),
        bare,
        prunable,
    };
    assert_eq!(
        got,
        vec![
            l("/src/app", Some("1"), Some("main"), false, false),
            l(
                "/w/app/pr-7",
                Some("2"),
                Some("octoloco/pr-7"),
                false,
                false
            ),
            l("/w/app/detached", Some("3"), None, false, false),
            l("/w/app/gone", Some("4"), Some("x"), false, true),
            l("/srv/bare.git", None, None, true, false),
        ]
    );
    // No trailing blank line, stray lines before the first record, and a
    // path with spaces.
    let got = parse_porcelain("HEAD stray\nworktree /a b/c\nHEAD 5\nfuture-key x");
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].path, PathBuf::from("/a b/c"));
    assert_eq!(got[0].head.as_deref(), Some("5"));
    assert!(parse_porcelain("").is_empty());
}

// --- W5 clause 2 (#86): database rows follow what git lists, and nothing on disk changes ---

#[test]
fn w5_c2_a_listed_worktree_is_kept_and_its_head_refreshed() {
    let f = Fixture::new("rec-kept");
    let w = open_in_worktree(&f.conn, PR_ID, NOW).unwrap();
    // The user commits inside the worktree.
    std::fs::write(w.path.join("work.txt"), "x").unwrap();
    sh_git(&w.path, &["add", "work.txt"]);
    sh_git(&w.path, &["commit", "-q", "-m", "local work"]);
    let head = sh_git(&w.path, &["rev-parse", "HEAD"]);
    let before = f.clone_state();
    assert_eq!(reconcile_worktrees(&f.conn, BOOT), Ok(report(1, 0, 0)));
    let rows = f.rows();
    assert_eq!(rows[0].2.as_deref(), Some("octoloco/pr-7"));
    assert_eq!(rows[0].3.as_deref(), Some(head.as_str()));
    assert_eq!(rows[0].4, None);
    assert_eq!(f.clone_state(), before);
    assert!(w.path.join("work.txt").is_file());
}

#[test]
fn w5_c2_a_deleted_or_git_removed_worktree_is_marked_removed() {
    let f = Fixture::new("rec-removed");
    let w = open_in_worktree(&f.conn, PR_ID, NOW).unwrap();
    // Deleted by hand: git lists it as prunable.
    std::fs::remove_dir_all(&w.path).unwrap();
    assert_eq!(reconcile_worktrees(&f.conn, BOOT), Ok(report(0, 1, 0)));
    assert_eq!(f.rows()[0].4.as_deref(), Some(BOOT));
    // A second run leaves the removed row as it was.
    assert_eq!(
        reconcile_worktrees(&f.conn, "2026-12-01T00:00:00Z"),
        Ok(report(0, 0, 0))
    );
    assert_eq!(f.rows()[0].4.as_deref(), Some(BOOT));

    // Removed through git: git no longer lists it at all.
    let f = Fixture::new("rec-git-removed");
    let w = open_in_worktree(&f.conn, PR_ID, NOW).unwrap();
    sh_git(
        &f.clone,
        &["worktree", "remove", "--force", w.path.to_str().unwrap()],
    );
    assert_eq!(reconcile_worktrees(&f.conn, BOOT), Ok(report(0, 1, 0)));
    assert_eq!(f.rows()[0].4.as_deref(), Some(BOOT));
}

#[test]
fn w5_c2_a_removed_row_git_lists_again_is_revived() {
    let f = Fixture::new("rec-revived");
    open_in_worktree(&f.conn, PR_ID, NOW).unwrap();
    f.conn
        .execute("UPDATE worktree SET removed_at = ?1", [NOW])
        .unwrap();
    assert_eq!(reconcile_worktrees(&f.conn, BOOT), Ok(report(0, 0, 1)));
    assert_eq!(f.rows()[0].4, None);
}

#[test]
fn w5_c2_an_unreadable_clone_is_reported_and_its_rows_kept() {
    let f = Fixture::new("rec-noclone");
    open_in_worktree(&f.conn, PR_ID, NOW).unwrap();
    let rows = f.rows();
    let gone = f.dir.join("moved-away");
    f.conn
        .execute("UPDATE repo SET local_path = ?1", [gone.to_str().unwrap()])
        .unwrap();
    let got = reconcile_worktrees(&f.conn, BOOT).unwrap();
    assert_eq!((got.kept, got.removed, got.revived), (0, 0, 0));
    assert_eq!(got.failed.len(), 1);
    assert_eq!(got.failed[0].0, "example-org/example-repo");
    assert_eq!(f.rows(), rows);
}

#[test]
fn w5_c2_worktrees_no_row_records_are_left_alone() {
    let f = Fixture::new("rec-foreign");
    open_in_worktree(&f.conn, PR_ID, NOW).unwrap();
    // The user's own worktree of the same clone.
    let own = f.dir.join("my-own-tree");
    sh_git(
        &f.clone,
        &["worktree", "add", "-q", own.to_str().unwrap(), "-b", "mine"],
    );
    let rows = f.rows();
    assert_eq!(reconcile_worktrees(&f.conn, BOOT), Ok(report(1, 0, 0)));
    assert_eq!(f.rows(), rows);
    assert!(own.join("README.md").is_file());
    let list = sh_git(&f.clone, &["worktree", "list", "--porcelain"]);
    assert!(
        list.contains(&format!("worktree {}", own.display()).replace('\\', "/")),
        "{list}"
    );
}

// --- W16: worktrees made outside the app are found and recorded, once ---

fn adopt(f: &Fixture) -> usize {
    let mut listed = Vec::new();
    for (repo, clone) in mapped_clones(&f.conn).unwrap() {
        listed.extend(
            linked_worktrees(&clone)
                .unwrap()
                .into_iter()
                .map(|l| (repo, l)),
        );
    }
    adopt_worktrees(&f.conn, &listed, NOW).unwrap()
}

#[test]
fn w16_worktrees_made_by_hand_are_recorded_once_and_the_clone_itself_never() {
    let f = Fixture::new("adopt");
    let add = |name: &str, args: &[&str]| {
        let dir = f.dir.join(name);
        let mut a = vec!["worktree", "add", "-q", dir.to_str().unwrap()];
        a.extend(args);
        sh_git(&f.clone, &a);
        dir
    };
    add("mine", &["-b", "mine"]);
    add("pr", &["-b", "octoloco/pr-7"]);
    add("loose", &["--detach"]);
    let before = f.clone_state();
    assert_eq!(adopt(&f), 3);
    let rows = f.rows();
    let of = |name: &str| rows.iter().find(|r| r.1.ends_with(name)).unwrap();
    assert_eq!(
        (of("mine").0.as_deref(), of("mine").2.as_deref()),
        (None, Some("mine"))
    );
    assert_eq!(of("pr").0.as_deref(), Some(PR_ID));
    assert_eq!(
        (of("loose").0.as_deref(), of("loose").2.as_deref()),
        (None, None)
    );
    assert_eq!(adopt(&f), 0, "a second scan adds nothing");
    assert_eq!(f.rows(), rows);
    assert_eq!(f.clone_state(), before);
}

#[test]
fn w16_a_branch_name_alone_does_not_link_a_pr_but_the_same_commit_does() {
    let f = Fixture::new("adopt-branch");
    let own = f.dir.join("fix");
    sh_git(
        &f.clone,
        &["worktree", "add", "-q", own.to_str().unwrap(), "-b", "fix"],
    );
    let pr = |sha: &str| {
        f.conn
            .execute(
                "UPDATE pull_request SET head_ref = 'fix', head_sha = ?1",
                [sha],
            )
            .unwrap();
        f.conn.execute("DELETE FROM worktree", []).unwrap();
        adopt(&f);
        f.rows()[0].0.clone()
    };
    assert_eq!(pr(&"0".repeat(40)), None);
    assert_eq!(
        pr(&sh_git(&own, &["rev-parse", "HEAD"])).as_deref(),
        Some(PR_ID)
    );
}
