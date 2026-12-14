//! W8 (#156): the open plan names the path, the origin fetch and the
//! launch action; a repo without origin returns the typed error.

use super::cmd::GitError;
use super::open::{LaunchAction, open_worktree};
use super::open_worktree::worktrees_dir;
use super::test_repo::{Fixture, PR_ID, PR_NUMBER, sh_git};

#[test]
fn plan_names_path_fetch_and_default_editor_launch() {
    let f = Fixture::new("plan-ok");
    let plan = open_worktree(&f.conn, PR_ID, None).unwrap();
    assert_eq!(
        plan.path,
        worktrees_dir(&f.clone).join(format!("pr-{PR_NUMBER}"))
    );
    assert_eq!(plan.fetch.remote, "origin");
    assert_eq!(
        plan.fetch.refspec,
        "+refs/pull/7/head:refs/heads/octoloco/pr-7"
    );
    assert_eq!(plan.launch, LaunchAction::Editor);
    let other = open_worktree(&f.conn, PR_ID, Some(LaunchAction::Terminal)).unwrap();
    assert_eq!(other.launch, LaunchAction::Terminal);
    // Planning writes nothing.
    assert!(!plan.path.exists());
    assert!(f.rows().is_empty());
}

#[test]
fn repo_without_origin_returns_typed_error() {
    let f = Fixture::new("plan-no-origin");
    sh_git(&f.clone, &["remote", "remove", "origin"]);
    assert_eq!(
        open_worktree(&f.conn, PR_ID, None),
        Err(GitError::NoOrigin("example-org/example-repo".into()))
    );
}
