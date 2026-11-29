//! #154 (W9): progress events arrive in order; cancelling removes the
//! partial directory and returns `Cancelled`.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use super::progress::{Progress, ProgressError, cleanup, create_worktree_streaming};
use super::test_repo::Fixture;
use super::worktree::Git;

fn git() -> Git {
    Git::system()
        .with_env("GIT_CONFIG_GLOBAL", "/dev/null")
        .with_env("GIT_CONFIG_NOSYSTEM", "1")
}

#[test]
fn creation_emits_started_then_lines_then_done() {
    let f = Fixture::new("progress-ok");
    let cancel = AtomicBool::new(false);
    let mut events = Vec::new();
    let path = create_worktree_streaming(
        &git(),
        &f.clone,
        &f.root,
        Path::new("pr-7"),
        "main",
        &cancel,
        |e| events.push(e),
    )
    .unwrap();
    assert!(path.join("README.md").exists());
    assert_eq!(
        events.first(),
        Some(&Progress::Started { path: path.clone() })
    );
    assert_eq!(events.last(), Some(&Progress::Done { path: path.clone() }));
    assert!(events.len() >= 3, "git reported no progress: {events:?}");
    assert!(
        events[1..events.len() - 1]
            .iter()
            .all(|e| matches!(e, Progress::Line(_)))
    );
}

#[test]
fn cancel_removes_partial_directory_and_returns_cancelled() {
    let f = Fixture::new("progress-cancel");
    let cancel = AtomicBool::new(false);
    let mut seen = Vec::new();
    let err = create_worktree_streaming(
        &git(),
        &f.clone,
        &f.root,
        Path::new("pr-7"),
        "main",
        &cancel,
        |e| {
            if matches!(e, Progress::Started { .. }) {
                cancel.store(true, Ordering::SeqCst);
            }
            seen.push(e);
        },
    )
    .unwrap_err();
    assert_eq!(err, ProgressError::Cancelled);
    assert!(!f.root.join("pr-7").exists());
    assert!(!seen.iter().any(|e| matches!(e, Progress::Done { .. })));
    let list = super::cmd::git(&f.clone, &["worktree", "list", "--porcelain"]).unwrap();
    assert_eq!(list.matches("worktree ").count(), 1, "{list}");
}

#[test]
fn cleanup_deletes_partial_target_directory() {
    let f = Fixture::new("progress-cleanup-partial");
    let target = f.root.join("partial");
    std::fs::create_dir_all(target.join("sub")).unwrap();
    std::fs::write(target.join("sub/half-written.txt"), "x").unwrap();
    cleanup(&git(), &f.clone, &target);
    assert!(!target.exists());
}

#[test]
fn cleanup_leaves_other_directories_untouched() {
    let f = Fixture::new("progress-cleanup-other");
    let target = f.root.join("partial");
    let other = f.root.join("keep");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("file.txt"), "keep me").unwrap();
    cleanup(&git(), &f.clone, &target);
    assert!(!target.exists());
    assert_eq!(
        std::fs::read_to_string(other.join("file.txt")).unwrap(),
        "keep me"
    );
    assert!(f.clone.join("README.md").exists());
}

#[test]
fn cleanup_drops_a_locked_initializing_worktree_entry() {
    let f = Fixture::new("progress-cleanup-locked");
    let target = f.root.join("pr-9");
    let t = target.to_str().unwrap();
    super::cmd::git(&f.clone, &["worktree", "add", "--detach", t, "main"]).unwrap();
    super::cmd::git(
        &f.clone,
        &["worktree", "lock", "--reason", "initializing", t],
    )
    .unwrap();
    cleanup(&git(), &f.clone, &target);
    assert!(!target.exists());
    let list = super::cmd::git(&f.clone, &["worktree", "list", "--porcelain"]).unwrap();
    assert_eq!(list.matches("worktree ").count(), 1, "{list}");
    assert!(!list.contains("initializing"), "{list}");
}
