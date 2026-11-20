//! W4 (#86): `open_in_worktree` fetches `pull/<n>/head`, runs `git worktree
//! add` under the root using `worktree_layout`, and records it, proved on
//! temp repos (a bare remote, a clone, simulated PR refs).

use std::path::{Path, PathBuf};

use super::cmd::GitError;
use super::open_worktree::{expand_root, open_in_worktree, pr_branch, render_layout};
use super::test_repo::{Fixture, PR_ID, PR_NUMBER, sh_git};

const NOW: &str = "2026-11-20T06:00:00Z";
const LATER: &str = "2026-11-21T06:00:00Z";

/// Local branches of the main clone.
fn branches(f: &Fixture) -> String {
    sh_git(&f.clone, &["branch", "--format=%(refname:short)"])
}

// --- W4 clause 1 (#86): fetches the PR head ref and runs git worktree add under the configured layout ---

#[test]
fn w4_c1_opens_the_pr_head_under_the_default_layout() {
    let f = Fixture::new("open-default");
    let before = f.clone_state();
    let w = open_in_worktree(&f.conn, PR_ID, NOW).unwrap();
    let want = f.root.join("example-repo").join(format!("pr-{PR_NUMBER}"));
    assert_eq!(w.path, want);
    assert_eq!(w.branch, pr_branch(PR_NUMBER));
    assert_eq!(w.head_sha, f.pr_head);
    // The worktree is the PR head, on the PR branch, and git knows it.
    assert_eq!(sh_git(&w.path, &["rev-parse", "HEAD"]), f.pr_head);
    assert_eq!(
        sh_git(&w.path, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "octoloco/pr-7"
    );
    assert!(w.path.join("pr7.txt").is_file());
    let list = sh_git(&f.clone, &["worktree", "list", "--porcelain"]);
    assert!(
        list.contains(&format!("worktree {}", want.display())),
        "{list}"
    );
    // The main clone's working tree, HEAD and branch are untouched (W1).
    assert_eq!(f.clone_state(), before);
}

#[test]
fn w4_c1_custom_layout_places_the_worktree() {
    let f = Fixture::new("open-layout");
    f.set("worktree_layout", "{root}/{org}/{repo}-{number}");
    let w = open_in_worktree(&f.conn, PR_ID, NOW).unwrap();
    assert_eq!(w.path, f.root.join("example-org").join("example-repo-7"));
    assert_eq!(sh_git(&w.path, &["rev-parse", "HEAD"]), f.pr_head);
}

#[test]
fn w4_c1_layouts_outside_the_root_are_refused_before_git_runs() {
    let f = Fixture::new("open-refused");
    for layout in [
        "{root}/../escape-{number}",
        "{root}/{repo}/../../x",
        "/elsewhere/{repo}/pr-{number}",
        "{root}",
        "{root}/./{repo}",
        "{root}/{repo}/{branch}",
        "relative/{repo}",
    ] {
        f.set("worktree_layout", layout);
        let got = open_in_worktree(&f.conn, PR_ID, NOW);
        assert!(matches!(got, Err(GitError::Layout(_))), "{layout}: {got:?}");
    }
    // Nothing was fetched, added or recorded.
    assert_eq!(branches(&f), "main");
    assert!(!f.root.exists());
    assert!(f.rows().is_empty());
}

#[test]
fn w4_c1_layout_and_root_rendering() {
    let root = Path::new("/w");
    let ok = |l: &str| render_layout(l, root, "acme", "web.app", 12);
    assert_eq!(
        ok("{root}/{repo}/pr-{number}"),
        Ok(PathBuf::from("/w/web.app/pr-12"))
    );
    assert_eq!(
        ok("{root}/{org}-{repo}-{number}"),
        Ok(PathBuf::from("/w/acme-web.app-12"))
    );
    for bad in ["{root}/{repo}/..", "{root}", "/x/{number}", "{root}/{nope}"] {
        assert!(matches!(ok(bad), Err(GitError::Layout(_))), "{bad}");
    }
    // Names that are not one plain path component are refused.
    for repo in ["..", ".", "a/b", "", "a b"] {
        assert!(
            render_layout("{root}/{repo}", root, "acme", repo, 1).is_err(),
            "{repo:?}"
        );
    }
    let home = Path::new("/home/u");
    assert_eq!(
        expand_root("~/worktrees", Some(home)),
        Ok(PathBuf::from("/home/u/worktrees"))
    );
    assert_eq!(expand_root("~", Some(home)), Ok(PathBuf::from("/home/u")));
    assert_eq!(expand_root("/abs", None), Ok(PathBuf::from("/abs")));
    assert!(expand_root("~/w", None).is_err());
    assert!(expand_root("rel/w", Some(home)).is_err());
    assert!(expand_root("~other/w", Some(home)).is_err());
}

#[test]
fn w4_c1_failures_are_typed_and_record_nothing() {
    let f = Fixture::new("open-fail");
    // No such PR stored.
    assert_eq!(
        open_in_worktree(&f.conn, "PR_missing", NOW),
        Err(GitError::UnknownPr("PR_missing".into()))
    );
    // A stored PR whose ref the remote does not have: fetch fails.
    f.add_pr("PR_kwDOExAmPl4AAAAB0nOrf8", 8);
    let got = open_in_worktree(&f.conn, "PR_kwDOExAmPl4AAAAB0nOrf8", NOW);
    assert!(
        matches!(&got, Err(GitError::Failed { op, .. }) if op == "fetch"),
        "{got:?}"
    );
    // A path already taken by something else is not overwritten.
    let taken = f.root.join("example-repo").join("pr-7");
    std::fs::create_dir_all(&taken).unwrap();
    std::fs::write(taken.join("mine.txt"), "keep").unwrap();
    let got = open_in_worktree(&f.conn, PR_ID, NOW);
    assert!(matches!(got, Err(GitError::PathTaken(_))), "{got:?}");
    assert_eq!(
        std::fs::read_to_string(taken.join("mine.txt")).unwrap(),
        "keep"
    );
    std::fs::remove_dir_all(&taken).unwrap();
    // A repo with no clone mapped.
    f.conn
        .execute("UPDATE repo SET local_path = NULL", [])
        .unwrap();
    assert_eq!(
        open_in_worktree(&f.conn, PR_ID, NOW),
        Err(GitError::NotCloned("example-org/example-repo".into()))
    );
    assert!(f.rows().is_empty());
}

// --- W4 clause 2 (#86): the new worktree is saved to the SQLite worktree table ---

#[test]
fn w4_c2_the_worktree_row_is_recorded_and_reused() {
    let f = Fixture::new("open-row");
    let w = open_in_worktree(&f.conn, PR_ID, NOW).unwrap();
    let path = w.path.to_str().unwrap().to_string();
    let row = (
        Some(PR_ID.to_string()),
        path.clone(),
        Some("octoloco/pr-7".to_string()),
        Some(f.pr_head.clone()),
        None,
    );
    assert_eq!(f.rows(), vec![row.clone()]);
    let (repo_id, created): (i64, String) = f
        .conn
        .query_row("SELECT repo_id, created_at FROM worktree", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!((repo_id, created.as_str()), (1, NOW));
    // Opening again reuses the live worktree: same id, no new row, no git.
    let again = open_in_worktree(&f.conn, PR_ID, LATER).unwrap();
    assert_eq!(again, w);
    assert_eq!(f.rows(), vec![row]);
}

#[test]
fn w4_c2_reopening_after_the_directory_was_deleted_fetches_the_new_head() {
    let f = Fixture::new("open-reopen");
    let w = open_in_worktree(&f.conn, PR_ID, NOW).unwrap();
    // The user deletes the directory by hand; the PR gets a force-push.
    std::fs::remove_dir_all(&w.path).unwrap();
    let new_head = f.push_pr_ref(PR_NUMBER, "pr 7 force-pushed");
    let again = open_in_worktree(&f.conn, PR_ID, LATER).unwrap();
    assert_eq!(again.path, w.path);
    assert_eq!(again.head_sha, new_head);
    assert_eq!(sh_git(&again.path, &["rev-parse", "HEAD"]), new_head);
    // Still one row for the path, live, with the new head and time.
    let rows = f.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].3.as_deref(), Some(new_head.as_str()));
    assert_eq!(rows[0].4, None);
    let created: String = f
        .conn
        .query_row("SELECT created_at FROM worktree", [], |r| r.get(0))
        .unwrap();
    assert_eq!(created, LATER);
}
