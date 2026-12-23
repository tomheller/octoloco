//! #210 (W2, W4, W9): the worktree commands list recorded worktrees, open
//! one with progress events and the created path, and remove only a clean
//! one after confirmation. Proved on temp repos (a bare remote, a clone and
//! a simulated PR ref) with a temp database.

use super::*;
use std::process::Command;

const PR_ID: &str = "PR_kwDOExAmPl4AAAAB0pEn07";
const NOW: &str = "2026-12-04T06:00:00Z";

fn sh(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

struct Fixture {
    dir: PathBuf,
    db: Db,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Fixture {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("octoloco-wt210-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = crate::platform::plain_path(std::fs::canonicalize(&dir).unwrap());
        let (remote, seed, clone) = (dir.join("remote.git"), dir.join("seed"), dir.join("clone"));
        let root = dir.join("worktrees");
        sh(&dir, &["init", "-q", "--bare", "-b", "main", "remote.git"]);
        sh(&dir, &["init", "-q", "-b", "main", "seed"]);
        std::fs::write(seed.join("README.md"), "main\n").unwrap();
        sh(&seed, &["add", "."]);
        sh(&seed, &["commit", "-q", "-m", "main"]);
        sh(
            &seed,
            &["remote", "add", "origin", remote.to_str().unwrap()],
        );
        sh(&seed, &["push", "-q", "origin", "main"]);
        sh(&seed, &["checkout", "-q", "-b", "side", "main"]);
        std::fs::write(seed.join("pr7.txt"), "pr\n").unwrap();
        sh(&seed, &["add", "."]);
        sh(&seed, &["commit", "-q", "-m", "pr 7"]);
        sh(&seed, &["push", "-q", "origin", "HEAD:refs/pull/7/head"]);
        sh(&dir, &["clone", "-q", remote.to_str().unwrap(), "clone"]);
        let db = Db::open(&dir.join("t.db")).unwrap();
        let (clone_s, root_s) = (clone.to_str().unwrap(), root.to_str().unwrap());
        db.write(|c| {
            c.execute_batch(
                "INSERT INTO account (id, login) VALUES (1, 'tom');
                 INSERT INTO org (id, account_id, login) VALUES (1, 1, 'example-org');",
            )?;
            c.execute(
                "INSERT INTO repo (id, org_id, name, full_name, local_path)
                 VALUES (1, 1, 'example-repo', 'example-org/example-repo', ?1)",
                [clone_s],
            )?;
            c.execute(
                "INSERT INTO pull_request (node_id, repo_id, number, title, url, state,
                     created_at, remote_updated_at, summary_fetched_at)
                 VALUES (?1, 1, 7, 't', 'https://example.invalid', 'OPEN',
                     '2026-11-01T00:00:00Z', '2026-11-01T00:00:00Z', '2026-11-01T00:00:00Z')",
                [PR_ID],
            )?;
            c.execute(
                "INSERT INTO setting (key, value) VALUES ('worktree_root', ?1)",
                [serde_json::to_string(root_s).unwrap()],
            )?;
            Ok(())
        })
        .unwrap();
        Fixture { dir, db }
    }

    fn open(
        &self,
    ) -> (
        Result<WorktreeInfo, WorktreeCommandError>,
        Vec<WorktreeProgress>,
    ) {
        let mut events = Vec::new();
        let r = open_worktree_with(&self.db, PR_ID, NOW, &AtomicBool::new(false), |e| {
            events.push(e);
        });
        (r, events)
    }

    fn removed_at(&self, id: i32) -> Option<String> {
        self.db
            .read(|c| {
                Ok(
                    c.query_row("SELECT removed_at FROM worktree WHERE id = ?1", [id], |r| {
                        r.get(0)
                    })?,
                )
            })
            .unwrap()
    }
}

/// Criterion 1: `list_worktrees` returns the recorded worktrees, not the
/// soft-deleted ones.
#[test]
fn list_worktrees_returns_the_recorded_worktrees() {
    let f = Fixture::new("list");
    assert!(list_worktrees_with(&f.db).unwrap().is_empty());
    f.db.write(|c| {
        c.execute_batch(
            "INSERT INTO worktree (repo_id, pr_id, path, branch, head_sha, created_at)
               VALUES (1, NULL, '/w/a', 'octoloco/pr-1', 'aaa', '2026-12-01T00:00:00Z');
             INSERT INTO worktree (repo_id, pr_id, path, branch, head_sha, created_at, removed_at)
               VALUES (1, NULL, '/w/b', 'octoloco/pr-2', 'bbb', '2026-12-01T00:00:00Z',
                       '2026-12-02T00:00:00Z');",
        )?;
        Ok(())
    })
    .unwrap();
    let rows = list_worktrees_with(&f.db).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].path, "/w/a");
    assert_eq!(rows[0].branch, "octoloco/pr-1");
    assert_eq!(rows[0].head_sha, "aaa");
}

/// W6: a worktree whose PR is merged or closed is flagged for cleanup; an open PR's is not.
#[test]
fn list_worktrees_flags_those_of_merged_or_closed_prs() {
    let f = Fixture::new("closed");
    f.db.write(|c| {
        c.execute_batch(&format!(
            "INSERT INTO worktree (repo_id, pr_id, path, branch, head_sha, created_at)
               VALUES (1, '{PR_ID}', '/w/a', 'octoloco/pr-7', 'aaa', '2026-12-01T00:00:00Z');"
        ))?;
        Ok(())
    })
    .unwrap();
    assert!(!list_worktrees_with(&f.db).unwrap()[0].pr_closed);
    f.db.write(|c| {
        c.execute(
            "UPDATE pull_request SET merged_at = '2026-12-02T00:00:00Z' WHERE node_id = ?1",
            [PR_ID],
        )?;
        Ok(())
    })
    .unwrap();
    assert!(list_worktrees_with(&f.db).unwrap()[0].pr_closed);
}

/// Criterion 2: opening emits progress in order and returns the created path.
#[test]
fn open_worktree_emits_progress_events_and_returns_the_created_path() {
    let f = Fixture::new("open");
    let (r, events) = f.open();
    let w = r.unwrap();
    let want = crate::git::open_worktree::worktrees_dir(&f.dir.join("clone")).join("pr-7");
    assert_eq!(Path::new(&w.path), want);
    assert!(want.join("pr7.txt").is_file());
    assert_eq!(w.branch, "octoloco/pr-7");
    assert_eq!(
        sh(&want, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "octoloco/pr-7"
    );
    let steps: Vec<_> = events.iter().map(|e| e.step).collect();
    assert_eq!(steps.first(), Some(&WorktreeStep::Fetching));
    assert_eq!(steps.get(1), Some(&WorktreeStep::Started));
    assert_eq!(steps.last(), Some(&WorktreeStep::Done));
    assert!(
        steps.contains(&WorktreeStep::Line),
        "no git lines: {steps:?}"
    );
    assert!(events.iter().all(|e| e.pr_id == PR_ID));
    assert_eq!(
        events.last().unwrap().path.as_deref(),
        Some(w.path.as_str())
    );
    // It is recorded, and a second open reuses it.
    assert_eq!(list_worktrees_with(&f.db).unwrap(), vec![w.clone()]);
    assert_eq!(f.open().0.unwrap(), w);
}

/// Commits made in the worktree and never pushed are kept on a branch of their
/// own when the worktree is opened again; a force push by the author is not
/// taken for such commits.
#[test]
fn reopening_keeps_commits_that_were_never_pushed() {
    let f = Fixture::new("keep");
    let (seed, clone) = (f.dir.join("seed"), f.dir.join("clone"));
    let kept = || sh(&clone, &["branch", "--list", "octoloco/pr-7-kept-*"]);
    let w = f.open().0.unwrap();
    remove_worktree_with(&f.db, w.id, true, NOW).unwrap();
    sh(&seed, &["commit", "-q", "--amend", "-m", "pr 7, again"]);
    let push = ["push", "-q", "-f", "origin", "HEAD:refs/pull/7/head"];
    sh(&seed, &push);
    let w = f.open().0.unwrap();
    assert_eq!(kept(), "", "the author's replaced commit is not mine");
    let path = PathBuf::from(&w.path);
    assert_eq!(
        sh(&path, &["rev-parse", "HEAD"]),
        sh(&seed, &["rev-parse", "HEAD"])
    );

    std::fs::write(path.join("fix.txt"), "mine\n").unwrap();
    sh(&path, &["add", "."]);
    sh(&path, &["commit", "-q", "-m", "my fix"]);
    let mine = sh(&path, &["rev-parse", "HEAD"]);
    remove_worktree_with(&f.db, w.id, true, NOW).unwrap();
    let (again, events) = f.open();
    let name = format!("octoloco/pr-7-kept-{}", &mine[..8]);
    assert_eq!(sh(&clone, &["rev-parse", &name]), mine);
    assert!(
        events
            .iter()
            .any(|e| e.line.as_deref().is_some_and(|l| l.contains(&name))),
        "{events:?}"
    );
    assert_eq!(
        sh(Path::new(&again.unwrap().path), &["rev-parse", "HEAD"]),
        sh(&seed, &["rev-parse", "HEAD"])
    );
}

/// W9: a cancelled open leaves no directory and no record.
#[test]
fn a_cancelled_open_leaves_nothing_behind() {
    let f = Fixture::new("cancel");
    let r = open_worktree_with(&f.db, PR_ID, NOW, &AtomicBool::new(true), |_| {});
    assert_eq!(r, Err(WorktreeCommandError::Cancelled));
    assert!(
        !crate::git::open_worktree::worktrees_dir(&f.dir.join("clone"))
            .join("pr-7")
            .exists()
    );
    assert!(list_worktrees_with(&f.db).unwrap().is_empty());
}

#[test]
fn open_worktree_refuses_unknown_prs_and_unmapped_repos() {
    let f = Fixture::new("open-refused");
    let cancel = AtomicBool::new(false);
    assert_eq!(
        open_worktree_with(&f.db, "nope", NOW, &cancel, |_| {}),
        Err(WorktreeCommandError::UnknownPr)
    );
    f.db.write(|c| {
        c.execute("UPDATE repo SET local_path = NULL", [])?;
        Ok(())
    })
    .unwrap();
    assert_eq!(
        open_worktree_with(&f.db, PR_ID, NOW, &cancel, |_| {}),
        Err(WorktreeCommandError::NotCloned)
    );
}

/// Criterion 3: removal needs confirmation, refuses a dirty worktree and
/// removes a clean one.
#[test]
fn remove_worktree_refuses_a_dirty_worktree_and_removes_a_clean_one() {
    let f = Fixture::new("remove");
    let w = f.open().0.unwrap();
    let path = PathBuf::from(&w.path);

    // Unconfirmed: refused, nothing changes.
    assert_eq!(
        remove_worktree_with(&f.db, w.id, false, NOW),
        Err(WorktreeCommandError::NotConfirmed)
    );
    assert!(path.is_dir());

    // Dirty (untracked file): refused, directory and row stay.
    std::fs::write(path.join("scratch.txt"), "wip").unwrap();
    assert_eq!(
        remove_worktree_with(&f.db, w.id, true, NOW),
        Err(WorktreeCommandError::Dirty)
    );
    assert!(path.join("scratch.txt").is_file());
    assert_eq!(f.removed_at(w.id), None);

    // Clean: removed, row soft-deleted, gone from the list.
    std::fs::remove_file(path.join("scratch.txt")).unwrap();
    remove_worktree_with(&f.db, w.id, true, NOW).unwrap();
    assert!(!path.exists());
    assert_eq!(f.removed_at(w.id).as_deref(), Some(NOW));
    assert!(list_worktrees_with(&f.db).unwrap().is_empty());

    // Removing it again, or an unknown id, is NotFound.
    assert_eq!(
        remove_worktree_with(&f.db, w.id, true, NOW),
        Err(WorktreeCommandError::NotFound)
    );
}

// --- #251: launch_worktree runs the configured editor or terminal on a path ---

#[derive(Default)]
struct FakeSpawner(Mutex<Vec<(String, Vec<String>)>>);

impl Spawner for FakeSpawner {
    fn spawn(&self, program: &str, args: &[String]) -> Result<(), LaunchError> {
        self.0
            .lock()
            .unwrap()
            .push((program.to_string(), args.to_vec()));
        Ok(())
    }
}

impl FakeSpawner {
    fn runs(&self) -> Vec<(String, Vec<String>)> {
        self.0.lock().unwrap().clone()
    }
}

fn launch_db(tag: &str, editor: &str, terminal: &str) -> (Db, PathBuf) {
    let dir = std::env::temp_dir().join(format!("octoloco-launch-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("t.db")).unwrap();
    let mut s = get_settings_with(&db).unwrap();
    s.editor = editor.into();
    s.terminal = terminal.into();
    crate::commands::settings::set_settings_with(&db, &s).unwrap();
    (db, dir)
}

#[test]
fn launch_worktree_editor_runs_the_editor_command_with_the_path() {
    let (db, dir) = launch_db("editor", "code --reuse-window", "kitty");
    let spawner = FakeSpawner::default();
    launch_worktree_with(&db, "/w/pr-7", ConfiguredCommand::Editor, &spawner).unwrap();
    assert_eq!(
        spawner.runs(),
        [(
            "code".to_string(),
            vec!["--reuse-window".to_string(), "/w/pr-7".to_string()]
        )]
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn launch_worktree_terminal_runs_the_terminal_command_with_the_path() {
    let (db, dir) = launch_db("terminal", "code", "kitty --directory");
    let spawner = FakeSpawner::default();
    launch_worktree_with(&db, "/w/pr-7", ConfiguredCommand::Terminal, &spawner).unwrap();
    assert_eq!(
        spawner.runs(),
        [(
            "kitty".to_string(),
            vec!["--directory".to_string(), "/w/pr-7".to_string()]
        )]
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn launch_worktree_with_an_empty_command_errors_and_runs_nothing() {
    let (db, dir) = launch_db("empty", "", "kitty");
    let spawner = FakeSpawner::default();
    assert_eq!(
        launch_worktree_with(&db, "/w/pr-7", ConfiguredCommand::Editor, &spawner),
        Err(LaunchError::EmptyCommand)
    );
    assert_eq!(
        launch_worktree_with(&db, "/w/\npr", ConfiguredCommand::Terminal, &spawner),
        Err(LaunchError::InvalidCommand)
    );
    assert!(spawner.runs().is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

// --- W16: the scan lists worktrees made outside the app and drops deleted ones ---

#[test]
fn w16_the_scan_records_outside_worktrees_as_not_removable_and_forgets_deleted_ones() {
    let f = Fixture::new("scan");
    let app = f.open().0.unwrap();
    // Under the configured root, but made by hand.
    let own = f.dir.join("worktrees").join("mine");
    sh(
        &f.dir.join("clone"),
        &["worktree", "add", "-q", own.to_str().unwrap(), "-b", "mine"],
    );
    let got = scan_worktrees_with(&f.db, NOW).unwrap();
    assert_eq!(
        got,
        WorktreeScan {
            clones: 1,
            found: 2,
            added: 1,
            removed: 0,
            unreadable: 0
        }
    );
    let list = list_worktrees_with(&f.db).unwrap();
    let managed: Vec<_> = list.iter().map(|w| (w.path.clone(), w.managed)).collect();
    assert_eq!(
        managed,
        [
            (app.path, true),
            (own.to_string_lossy().into_owned(), false)
        ]
    );

    std::fs::remove_dir_all(&own).unwrap();
    let got = scan_worktrees_with(&f.db, NOW).unwrap();
    assert_eq!((got.found, got.added, got.removed), (1, 0, 1));
    assert_eq!(list_worktrees_with(&f.db).unwrap().len(), 1);

    std::fs::rename(f.dir.join("clone"), f.dir.join("moved")).unwrap();
    let got = scan_worktrees_with(&f.db, NOW).unwrap();
    assert_eq!((got.clones, got.unreadable, got.removed), (1, 1, 0));
    assert_eq!(list_worktrees_with(&f.db).unwrap().len(), 1);
}
