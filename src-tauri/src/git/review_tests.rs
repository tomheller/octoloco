//! U58, U60, U61: a PR's changes read from a clone, against real temp repos.

use super::*;
use crate::git::test_repo::{Fixture, PR_NUMBER, sh_git};

fn put(dir: &Path, path: &str, text: impl AsRef<[u8]>) {
    let p = dir.join(path);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// Commits everything in the seed and pushes it to `to`.
fn push(seed: &Path, to: &str) -> String {
    sh_git(seed, &["add", "-A"]);
    sh_git(seed, &["commit", "-q", "--allow-empty", "-m", "x"]);
    sh_git(seed, &["push", "-q", "-f", "origin", &format!("HEAD:{to}")]);
    sh_git(seed, &["rev-parse", "HEAD"])
}

const PR: &str = "refs/pull/7/head";
const TEN: &str = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n";

fn file<'a>(files: &'a [FileChange], path: &str) -> &'a FileChange {
    files
        .iter()
        .find(|f| f.path == path)
        .unwrap_or_else(|| panic!("no {path} in {files:?}"))
}

#[test]
fn lists_every_kind_of_change_and_leaves_the_clone_alone() {
    let f = Fixture::new("rv-list");
    let seed = f.dir.join("seed");
    sh_git(&seed, &["checkout", "-q", "main"]);
    put(&seed, "keep.txt", TEN);
    put(&seed, "old name.txt", TEN.repeat(3));
    put(&seed, "gone.txt", "bye\n");
    push(&seed, "main");
    sh_git(&seed, &["checkout", "-q", "-b", "work"]);
    put(&seed, "keep.txt", TEN.replace("5\n", "five\nsix\n"));
    // Windows allows no tab in a file name.
    let new_name = if cfg!(windows) {
        "néw name.txt"
    } else {
        "néw\tname.txt"
    };
    sh_git(&seed, &["mv", "old name.txt", new_name]);
    std::fs::remove_file(seed.join("gone.txt")).unwrap();
    put(&seed, "a/pic.png", [0x89, b'P', 0, 1]);
    push(&seed, PR);
    // The base branch moves on; that is not the PR's change.
    sh_git(&seed, &["checkout", "-q", "main"]);
    put(&seed, "elsewhere.txt", "x\n");
    push(&seed, "main");

    // The user's own diff settings do not change the answer.
    for (k, v) in [
        ("diff.noprefix", "true"),
        ("color.diff", "always"),
        ("diff.renames", "false"),
        ("diff.interHunkContext", "50"),
    ] {
        sh_git(&f.clone, &["config", k, v]);
    }
    let before = f.clone_state();
    let tracked = sh_git(&f.clone, &["rev-parse", "origin/main"]);
    let t = fetch_tips(&f.clone, PR_NUMBER, "main").unwrap();
    let base = merge_base(&f.clone, &t.base, &t.head).unwrap();
    let files = changed_files(&f.clone, &base, &t.head).unwrap();
    assert_eq!(files.len(), 4, "{files:?}");
    let keep = file(&files, "keep.txt");
    assert_eq!(
        (keep.status, keep.additions, keep.deletions),
        ("modified", 2, 1)
    );
    let moved = file(&files, new_name);
    assert_eq!(moved.status, "renamed");
    assert_eq!(moved.old_path.as_deref(), Some("old name.txt"));
    let gone = file(&files, "gone.txt");
    assert_eq!((gone.status, gone.new_blob.is_none()), ("removed", true));
    let pic = file(&files, "a/pic.png");
    assert!(pic.binary && pic.old_blob.is_none());
    assert_eq!(f.clone_state(), before);
    assert_eq!(sh_git(&f.clone, &["rev-parse", "origin/main"]), tracked);
    assert_eq!(sh_git(&f.clone, &["branch", "--list"]), "* main");
}

#[test]
fn a_text_diff_gives_both_versions_and_the_changed_stretches() {
    let f = Fixture::new("rv-text");
    let blob = |name: &str, text: &str| {
        put(&f.clone, name, text);
        sh_git(&f.clone, &["hash-object", "-w", name])
    };
    let old = blob("o", TEN);
    let new = blob("n", "0\n1\n2\n3\n  4\n5\n6\nseven\n8\n10\n");
    let diff = |ws| match text_diff(&f.clone, Some(&old), Some(&new), ws).unwrap() {
        TextDiff::Text { changes, .. } => changes
            .iter()
            .map(|c| (c.old_start, c.old_count, c.new_start, c.new_count))
            .collect::<Vec<_>>(),
        d => panic!("{d:?}"),
    };
    assert_eq!(
        diff(false),
        [(0, 0, 0, 1), (3, 1, 4, 1), (6, 1, 7, 1), (8, 1, 9, 0)]
    );
    assert_eq!(diff(true), [(0, 0, 0, 1), (6, 1, 7, 1), (8, 1, 9, 0)]);

    let added = text_diff(&f.clone, None, Some(&blob("a", "x\ny")), false).unwrap();
    let TextDiff::Text { old, new, changes } = added else {
        panic!("not text");
    };
    assert_eq!((old.as_str(), new.as_str()), ("", "x\ny"));
    assert_eq!((changes[0].old_count, changes[0].new_count), (0, 2));

    let bin = blob("b", "a\0b");
    assert_eq!(
        text_diff(&f.clone, None, Some(&bin), false).unwrap(),
        TextDiff::Binary
    );
    assert!(text_diff(&f.clone, None, Some("--help"), false).is_err());
}

#[test]
fn since_a_review_leaves_out_what_a_rebase_brought_in() {
    let f = Fixture::new("rv-since");
    let seed = f.dir.join("seed");
    sh_git(&seed, &["checkout", "-q", "main"]);
    put(&seed, "shared.txt", TEN);
    push(&seed, "main");
    sh_git(&seed, &["checkout", "-q", "-b", "work"]);
    put(&seed, "shared.txt", TEN.replace("9\n", "nine\n"));
    put(&seed, "mine.txt", "one\n");
    let reviewed = push(&seed, PR);
    let t = fetch_tips(&f.clone, PR_NUMBER, "main").unwrap();
    let (none, exact) = changed_since(&f.clone, &t.base, &reviewed, &t.head).unwrap();
    assert!(none.is_empty() && exact);
    keep_reviewed(&f.clone, PR_NUMBER, &reviewed).unwrap();

    // main changes the same file; the PR is rebased onto it and edited.
    sh_git(&seed, &["checkout", "-q", "main"]);
    put(&seed, "shared.txt", TEN.replace("1\n2\n", "one\n2\n"));
    push(&seed, "main");
    sh_git(&seed, &["checkout", "-q", "work"]);
    sh_git(&seed, &["rebase", "-q", "main"]);
    put(&seed, "mine.txt", "two\n");
    push(&seed, PR);

    let t = fetch_tips(&f.clone, PR_NUMBER, "main").unwrap();
    assert!(have_commit(&f.clone, &reviewed));
    let (files, exact) = changed_since(&f.clone, &t.base, &reviewed, &t.head).unwrap();
    assert!(exact);
    assert_eq!(files.len(), 1, "only my edit: {files:?}");
    assert_eq!(files[0].path, "mine.txt");
}

#[test]
fn since_a_review_falls_back_when_the_replay_conflicts() {
    let f = Fixture::new("rv-conflict");
    let seed = f.dir.join("seed");
    sh_git(&seed, &["checkout", "-q", "main"]);
    put(&seed, "a.txt", "a\n");
    push(&seed, "main");
    sh_git(&seed, &["checkout", "-q", "-b", "work"]);
    put(&seed, "a.txt", "mine\n");
    let reviewed = push(&seed, PR);
    fetch_tips(&f.clone, PR_NUMBER, "main").unwrap();
    sh_git(&seed, &["checkout", "-q", "main"]);
    put(&seed, "a.txt", "theirs\n");
    put(&seed, "unrelated.txt", "x\n");
    push(&seed, "main");
    sh_git(&seed, &["checkout", "-q", "-B", "work", "main"]);
    put(&seed, "a.txt", "both\n");
    push(&seed, PR);
    let t = fetch_tips(&f.clone, PR_NUMBER, "main").unwrap();
    let (files, exact) = changed_since(&f.clone, &t.base, &reviewed, &t.head).unwrap();
    assert!(!exact);
    let paths: Vec<_> = files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["a.txt"], "unrelated base changes are left out");
}

#[test]
fn an_image_in_lfs_is_read_from_its_local_copy() {
    let f = Fixture::new("rv-lfs");
    let oid = "ab".repeat(32);
    let pointer = format!("version https://git-lfs.github.com/spec/v1\noid sha256:{oid}\nsize 3\n");
    put(&f.clone, "p.png", pointer);
    let blob = sh_git(&f.clone, &["hash-object", "-w", "p.png"]);
    assert_eq!(image(&f.clone, &blob).unwrap(), Image::Lfs);
    put(&f.clone, &format!(".git/lfs/objects/ab/ab/{oid}"), "PNG");
    assert_eq!(
        image(&f.clone, &blob).unwrap(),
        Image::Bytes(b"PNG".to_vec())
    );
}

#[test]
fn odd_base_branch_names_are_refused() {
    let f = Fixture::new("rv-base");
    for b in ["", "a b", "a:refs/heads/main", "x*"] {
        assert!(matches!(
            fetch_tips(&f.clone, PR_NUMBER, b),
            Err(GitError::Layout(_))
        ));
    }
    assert!(local_tips(&f.clone, PR_NUMBER).is_none());
}

#[test]
fn comments_fit_around_changes_and_lines_are_found_again() {
    let ch = |old_start, old_count, new_start, new_count| Change {
        old_start,
        old_count,
        new_start,
        new_count,
    };
    let text = |n: usize| "x\n".repeat(n);
    let cases = [
        // In the middle, at the start, at the end, and with nothing around it.
        (vec![ch(10, 1, 10, 2)], 30, 31, vec![ch(7, 7, 7, 8)]),
        (vec![ch(0, 0, 0, 1)], 10, 11, vec![ch(0, 3, 0, 4)]),
        (vec![ch(9, 1, 9, 1)], 10, 10, vec![ch(6, 4, 6, 4)]),
        (vec![ch(0, 0, 0, 5)], 0, 5, vec![ch(0, 0, 0, 5)]),
        // Six lines between two changes join them, seven do not.
        (
            vec![ch(4, 1, 4, 1), ch(11, 1, 11, 1)],
            30,
            30,
            vec![ch(1, 14, 1, 14)],
        ),
        (
            vec![ch(4, 1, 4, 1), ch(12, 1, 12, 1)],
            30,
            30,
            vec![ch(1, 7, 1, 7), ch(9, 7, 9, 7)],
        ),
    ];
    for (changes, old, new, want) in cases {
        assert_eq!(comment_hunks(&changes, &text(old), &text(new)), want);
    }
    let changes = [ch(2, 0, 2, 3), ch(5, 2, 8, 0)];
    let moved: Vec<_> = (0..9).map(|l| moved_line(&changes, l)).collect();
    assert_eq!(
        moved,
        [
            Some(0),
            Some(1),
            Some(5),
            Some(6),
            Some(7),
            None,
            None,
            Some(8),
            Some(9)
        ]
    );
}
