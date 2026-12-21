//! #84 (W1, W2, W7): integration tests on temp repos: a bare remote, a
//! clone, and a simulated PR ref (`refs/pull/7/head`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::*;

/// git isolated from the user's and system config; no hooks.
fn git() -> Git {
    Git::system()
        .with_env("GIT_CONFIG_GLOBAL", "/dev/null")
        .with_env("GIT_CONFIG_NOSYSTEM", "1")
        .with_env("GIT_AUTHOR_NAME", "t")
        .with_env("GIT_AUTHOR_EMAIL", "t@example.com")
        .with_env("GIT_COMMITTER_NAME", "t")
        .with_env("GIT_COMMITTER_EMAIL", "t@example.com")
}

/// Runs a test-setup git command and returns trimmed stdout.
fn sh(dir: &Path, args: &[&str]) -> String {
    let os: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_ref()).collect();
    let out = git().command(dir, &os).output().unwrap();
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

struct Fixture {
    tmp: PathBuf,
    clone: PathBuf,
    root: PathBuf,
    pr_sha: String,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.tmp);
    }
}

/// A bare remote with `main` and a PR ref `refs/pull/7/head`, a clone of
/// it that fetched the PR ref (as W4 will), and an empty worktree root.
fn fixture(tag: &str) -> Fixture {
    let tmp = std::env::temp_dir().join(format!("octoloco-i84-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let remote = tmp.join("remote.git");
    let seed = tmp.join("seed");
    let clone = tmp.join("clone");
    std::fs::create_dir_all(&remote).unwrap();
    std::fs::create_dir_all(&seed).unwrap();
    sh(&remote, &["init", "-q", "--bare", "-b", "main"]);
    sh(&seed, &["init", "-q", "-b", "main"]);
    std::fs::write(seed.join("README.md"), "main\n").unwrap();
    std::fs::write(seed.join("lib.rs"), "fn main() {}\n").unwrap();
    sh(&seed, &["add", "."]);
    sh(&seed, &["commit", "-q", "-m", "init"]);
    sh(
        &seed,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    sh(&seed, &["push", "-q", "origin", "main"]);
    sh(&seed, &["switch", "-q", "-c", "feature"]);
    std::fs::write(seed.join("lib.rs"), "fn main() { pr(); }\n").unwrap();
    std::fs::write(seed.join("pr.txt"), "only in the PR\n").unwrap();
    sh(&seed, &["add", "."]);
    sh(&seed, &["commit", "-q", "-m", "pr"]);
    let pr_sha = sh(&seed, &["rev-parse", "HEAD"]);
    sh(&seed, &["push", "-q", "origin", "HEAD:refs/pull/7/head"]);
    sh(
        &tmp,
        &[
            "clone",
            "-q",
            remote.to_str().unwrap(),
            clone.to_str().unwrap(),
        ],
    );
    sh(
        &clone,
        &[
            "fetch",
            "-q",
            "origin",
            "+refs/pull/7/head:refs/remotes/origin/pr/7",
        ],
    );
    Fixture {
        root: tmp.join("worktrees"),
        tmp,
        clone,
        pr_sha,
    }
}

/// The main clone's observable state: every working-tree file (outside
/// `.git`) with its bytes, HEAD, branch list and porcelain status.
fn main_state(clone: &Path) -> (BTreeMap<PathBuf, Vec<u8>>, String, String, String) {
    fn walk(dir: &Path, base: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.file_name().is_some_and(|n| n == ".git") {
                continue;
            }
            if p.is_dir() {
                walk(&p, base, out);
            } else {
                out.insert(
                    p.strip_prefix(base).unwrap().to_path_buf(),
                    std::fs::read(&p).unwrap(),
                );
            }
        }
    }
    let mut files = BTreeMap::new();
    walk(clone, clone, &mut files);
    (
        files,
        sh(clone, &["rev-parse", "HEAD"]),
        sh(clone, &["branch", "--list", "--format=%(refname)"]),
        sh(clone, &["status", "--porcelain", "--untracked-files=all"]),
    )
}

fn linked(f: &Fixture) -> Vec<PathBuf> {
    sh(&f.clone, &["worktree", "list", "--porcelain"])
        .lines()
        .filter_map(|l| l.strip_prefix("worktree "))
        .skip(1)
        .map(PathBuf::from)
        .collect()
}

fn create(f: &Fixture, rel: &str) -> WorktreeResult<PathBuf> {
    create_worktree(&git(), &f.clone, &f.root, Path::new(rel), "origin/pr/7")
}

// --- W1 / W7: creation under the central root; the main tree is untouched ---

#[test]
fn w1_creates_the_pr_worktree_under_the_root_and_leaves_the_main_tree_alone() {
    let f = fixture("create");
    let before = main_state(&f.clone);
    let wt = create(&f, "octo/repo/pr-7").unwrap();

    assert_eq!(
        wt,
        crate::platform::plain_path(f.root.canonicalize().unwrap()).join("octo/repo/pr-7")
    );
    assert!(wt.starts_with(crate::platform::plain_path(f.root.canonicalize().unwrap())));
    assert_eq!(sh(&wt, &["rev-parse", "HEAD"]), f.pr_sha);
    assert_eq!(
        std::fs::read_to_string(wt.join("pr.txt")).unwrap(),
        "only in the PR\n"
    );
    assert_eq!(sh(&wt, &["status", "--porcelain"]), "");
    assert_eq!(linked(&f), std::slice::from_ref(&wt));

    // The main clone: same files and bytes, same HEAD, no new branch, clean.
    assert_eq!(main_state(&f.clone), before);
    assert!(!f.clone.join("pr.txt").exists());
}

// The odd folder name holds characters Windows does not allow in a file name.
#[cfg(unix)]
#[test]
fn w1_paths_are_passed_as_arguments_never_through_a_shell() {
    let f = fixture("argv");
    let rel = "we ird/$(touch pwned); echo `id` > x & 'q\"/pr 7";
    let wt = create(&f, rel).unwrap();
    assert!(wt.join("pr.txt").exists());
    assert!(wt.ends_with("pr 7"));
    for dir in [&f.tmp, &f.clone, &f.root] {
        assert!(!dir.join("pwned").exists());
        assert!(!dir.join("x").exists());
    }
}

// Uses a literal Unix home (`/home/u`), which is not absolute on Windows.
#[cfg(unix)]
#[test]
fn w1_root_from_settings_expands_home_and_refuses_relative_roots() {
    let home = Path::new("/home/u");
    assert_eq!(
        expand_root("~/worktrees", Some(home)).unwrap(),
        Path::new("/home/u/worktrees")
    );
    assert_eq!(expand_root("~", Some(home)).unwrap(), home);
    assert_eq!(expand_root("/srv/wt", None).unwrap(), Path::new("/srv/wt"));
    for bad in ["worktrees", "./w", "~other/w", "/a/../b", "", "~/../etc"] {
        assert_eq!(
            expand_root(bad, Some(home)),
            Err(WorktreeError::InvalidRoot),
            "{bad:?}"
        );
    }
    assert_eq!(expand_root("~/w", None), Err(WorktreeError::InvalidRoot));
}

#[test]
fn w1_refuses_targets_outside_the_root_or_inside_the_main_tree() {
    let f = fixture("refuse");
    let before = main_state(&f.clone);
    let g = git();
    let pr = "origin/pr/7";

    for rel in ["../escape", "a/../../escape", "/abs/path", "", "."] {
        assert_eq!(
            create_worktree(&g, &f.clone, &f.root, Path::new(rel), pr),
            Err(WorktreeError::InvalidPath),
            "{rel:?}"
        );
    }
    assert!(!f.tmp.join("escape").exists());

    // A root inside the main clone, existing or not, is refused.
    for root in [
        f.clone.join("wt"),
        f.clone.clone(),
        f.clone.join("sub/deeper"),
    ] {
        assert_eq!(
            create_worktree(&g, &f.clone, &root, Path::new("pr-7"), pr),
            Err(WorktreeError::InsideMainTree),
            "{root:?}"
        );
    }
    // Relative roots are refused.
    assert_eq!(
        create_worktree(&g, &f.clone, Path::new("worktrees"), Path::new("pr-7"), pr),
        Err(WorktreeError::InvalidRoot)
    );
    // A ref that looks like an option is never handed to git.
    for r in ["--orphan=x", "-b", "", "a b", "main\n"] {
        assert_eq!(
            create_worktree(&g, &f.clone, &f.root, Path::new("pr-7"), r),
            Err(WorktreeError::InvalidRef),
            "{r:?}"
        );
    }
    // A symlinked directory under the root cannot lead out of it. (Creating a
    // symlink needs a privilege on Windows, so this check runs on Unix only.)
    std::fs::create_dir_all(&f.root).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&f.tmp, f.root.join("link")).unwrap();
        assert_eq!(
            create_worktree(&g, &f.clone, &f.root, Path::new("link/pr-7"), pr),
            Err(WorktreeError::OutsideRoot)
        );
    }
    // An existing target is refused.
    create(&f, "pr-7").unwrap();
    assert_eq!(create(&f, "pr-7"), Err(WorktreeError::Exists));
    // An unknown ref is a git failure, not a panic.
    assert_eq!(
        create_worktree(&g, &f.clone, &f.root, Path::new("pr-8"), "origin/pr/8"),
        Err(WorktreeError::Git { op: "worktree add" })
    );

    assert_eq!(main_state(&f.clone), before);
    assert!(linked(&f).len() == 1, "{:?}", linked(&f));
}

// --- W2: removal refuses a dirty worktree ---

#[test]
fn w2_clean_worktree_is_removed() {
    let f = fixture("rm-clean");
    let before = main_state(&f.clone);
    let wt = create(&f, "pr-7").unwrap();
    remove_worktree(&git(), &f.clone, &f.root, &wt).unwrap();
    assert!(!wt.exists());
    assert!(linked(&f).is_empty());
    assert_eq!(main_state(&f.clone), before);
}

#[test]
fn w2_dirty_worktree_is_refused_with_a_typed_error_and_kept() {
    let f = fixture("rm-dirty");
    let g = git();
    type Dirtier = fn(&Path);
    let cases: [(&str, Dirtier, WorktreeError); 5] = [
        (
            "modified",
            |wt| std::fs::write(wt.join("lib.rs"), "edited\n").unwrap(),
            WorktreeError::Dirty {
                modified: 1,
                untracked: 0,
            },
        ),
        (
            "untracked",
            |wt| std::fs::write(wt.join("new.txt"), "new\n").unwrap(),
            WorktreeError::Dirty {
                modified: 0,
                untracked: 1,
            },
        ),
        (
            "untracked-nested",
            |wt| {
                std::fs::create_dir_all(wt.join("a/b")).unwrap();
                std::fs::write(wt.join("a/b/c.txt"), "x").unwrap();
            },
            WorktreeError::Dirty {
                modified: 0,
                untracked: 1,
            },
        ),
        (
            "staged",
            |wt| {
                std::fs::write(wt.join("README.md"), "staged\n").unwrap();
                sh(wt, &["add", "README.md"]);
            },
            WorktreeError::Dirty {
                modified: 1,
                untracked: 0,
            },
        ),
        (
            "deleted-and-untracked",
            |wt| {
                std::fs::remove_file(wt.join("pr.txt")).unwrap();
                std::fs::write(wt.join("n1"), "1").unwrap();
                std::fs::write(wt.join("n2"), "2").unwrap();
            },
            WorktreeError::Dirty {
                modified: 1,
                untracked: 2,
            },
        ),
    ];
    for (name, dirty, want) in cases {
        let wt = create(&f, name).unwrap();
        dirty(&wt);
        let snapshot = main_state(&wt);
        assert_eq!(
            remove_worktree(&g, &f.clone, &f.root, &wt),
            Err(want),
            "{name}"
        );
        assert!(wt.exists(), "{name}: worktree removed");
        assert_eq!(main_state(&wt), snapshot, "{name}: files changed");
        assert!(linked(&f).contains(&wt), "{name}: unregistered");
    }
}

#[test]
fn w2_removal_refuses_anything_but_a_linked_worktree_under_the_root() {
    let f = fixture("rm-refuse");
    let g = git();
    let before = main_state(&f.clone);
    let wt = create(&f, "pr-7").unwrap();

    // The main clone itself, and the root.
    assert_eq!(
        remove_worktree(&g, &f.clone, &f.root, &f.clone),
        Err(WorktreeError::OutsideRoot)
    );
    assert_eq!(
        remove_worktree(&g, &f.clone, &f.root, &f.root),
        Err(WorktreeError::OutsideRoot)
    );
    // A root that is the main clone cannot be used to remove it.
    assert_eq!(
        remove_worktree(&g, &f.clone, &f.tmp, &f.clone),
        Err(WorktreeError::InsideMainTree)
    );
    // A plain directory under the root that git does not know.
    std::fs::create_dir_all(f.root.join("stray")).unwrap();
    assert_eq!(
        remove_worktree(&g, &f.clone, &f.root, &f.root.join("stray")),
        Err(WorktreeError::NotAWorktree)
    );
    assert!(f.root.join("stray").exists());
    // A path that does not exist.
    assert_eq!(
        remove_worktree(&g, &f.clone, &f.root, &f.root.join("missing")),
        Err(WorktreeError::NotAWorktree)
    );
    // A real worktree reached through `..` from outside the root.
    let sneaky = f.clone.join("..").join("worktrees").join("pr-7");
    remove_worktree(&g, &f.clone, &f.root, &sneaky).unwrap();
    assert!(!wt.exists());
    assert_eq!(main_state(&f.clone), before);
}

#[test]
fn errors_carry_no_git_output() {
    let f = fixture("err");
    let err = create_worktree(
        &git(),
        &f.clone,
        &f.root,
        Path::new("x"),
        "nope/does-not-exist",
    )
    .unwrap_err();
    let text = format!("{err} {err:?}");
    assert!(!text.contains("nope"), "{text}");
    assert!(!text.contains("fatal"), "{text}");
}

// --- #99 (W1): a symlinked parent never leads to writes outside the root ---

#[cfg(unix)]
#[test]
fn w1_symlinked_parent_creates_nothing_outside_the_root() {
    let f = fixture("symlink-parent");
    let outside = f.tmp.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::create_dir_all(&f.root).unwrap();
    std::os::unix::fs::symlink(&outside, f.root.join("owner")).unwrap();

    assert_eq!(
        create(&f, "owner/sub/repo"),
        Err(WorktreeError::OutsideRoot)
    );
    assert!(!outside.join("sub").exists());
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
    assert!(linked(&f).is_empty(), "{:?}", linked(&f));

    // A normal owner/repo path under the root still works.
    let wt = create(&f, "octo/repo").unwrap();
    assert!(wt.starts_with(crate::platform::plain_path(f.root.canonicalize().unwrap())));
    assert!(wt.join("pr.txt").exists());
}
