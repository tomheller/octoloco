//! Temp-repo fixtures for git tests (W7): a bare remote, a clone of it,
//! simulated PR refs (`refs/pull/<n>/head`) pushed to the remote, and a
//! database whose repo row maps to the clone. Setup commands ignore the
//! user's global and system git config so signing or hooks never apply.

use std::path::{Path, PathBuf};
use std::process::Command;

use rusqlite::{Connection, params};

use crate::db::open_in_memory;

pub const PR_ID: &str = "PR_kwDOExAmPl4AAAAB0pEn07";
pub const PR_NUMBER: i64 = 7;

/// Runs setup git in `dir`; panics with stderr on failure.
pub fn sh_git(dir: &Path, args: &[&str]) -> String {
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

/// A scratch directory holding `remote.git`, `clone` and the worktree root.
pub struct Fixture {
    pub dir: PathBuf,
    pub clone: PathBuf,
    pub root: PathBuf,
    /// The commit `refs/pull/7/head` points at.
    pub pr_head: String,
    pub conn: Connection,
}

impl Fixture {
    pub fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "octoloco-git-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Without the \\?\ prefix: git reads that as a host name when it is a remote.
        let dir = crate::platform::plain_path(std::fs::canonicalize(&dir).unwrap());
        let remote = dir.join("remote.git");
        let seed = dir.join("seed");
        let clone = dir.join("clone");
        let root = dir.join("worktrees");
        sh_git(&dir, &["init", "-q", "--bare", "-b", "main", "remote.git"]);
        sh_git(&dir, &["init", "-q", "-b", "main", "seed"]);
        std::fs::write(seed.join("README.md"), "main\n").unwrap();
        sh_git(&seed, &["add", "README.md"]);
        sh_git(&seed, &["commit", "-q", "-m", "main"]);
        sh_git(
            &seed,
            &["remote", "add", "origin", remote.to_str().unwrap()],
        );
        sh_git(&seed, &["push", "-q", "origin", "main"]);
        sh_git(&dir, &["clone", "-q", remote.to_str().unwrap(), "clone"]);
        let mut f = Fixture {
            pr_head: String::new(),
            conn: open_in_memory().unwrap(),
            dir,
            clone,
            root,
        };
        f.pr_head = f.push_pr_ref(PR_NUMBER, "pr 7 change");
        f.seed_db();
        f
    }

    /// Commits on a side branch of the seed and pushes it as
    /// `refs/pull/<n>/head` (GitHub's PR ref); returns the commit.
    pub fn push_pr_ref(&self, n: i64, msg: &str) -> String {
        let seed = self.dir.join("seed");
        sh_git(
            &seed,
            &["checkout", "-q", "-B", &format!("side-{n}"), "main"],
        );
        std::fs::write(seed.join(format!("pr{n}.txt")), msg).unwrap();
        sh_git(&seed, &["add", "."]);
        sh_git(&seed, &["commit", "-q", "-m", msg]);
        let sha = sh_git(&seed, &["rev-parse", "HEAD"]);
        sh_git(
            &seed,
            &[
                "push",
                "-q",
                "-f",
                "origin",
                &format!("HEAD:refs/pull/{n}/head"),
            ],
        );
        sha
    }

    fn seed_db(&self) {
        self.conn
            .execute_batch(
                "INSERT INTO account (id, login) VALUES (1, 'tom');
                 INSERT INTO org (id, account_id, login) VALUES (1, 1, 'example-org');",
            )
            .unwrap();
        self.conn
            .execute(
                "INSERT INTO repo (id, org_id, name, full_name, local_path)
                 VALUES (1, 1, 'example-repo', 'example-org/example-repo', ?1)",
                [self.clone.to_str().unwrap()],
            )
            .unwrap();
        self.add_pr(PR_ID, PR_NUMBER);
        self.set("worktree_root", self.root.to_str().unwrap());
    }

    pub fn add_pr(&self, id: &str, n: i64) {
        self.conn
            .execute(
                "INSERT INTO pull_request (node_id, repo_id, number, title, url, state,
                     created_at, remote_updated_at, summary_fetched_at)
                 VALUES (?1, 1, ?2, 't', 'https://example.invalid', 'OPEN',
                     '2026-11-01T00:00:00Z', '2026-11-01T00:00:00Z', '2026-11-01T00:00:00Z')",
                params![id, n],
            )
            .unwrap();
    }

    /// Stores a string setting as JSON, as `settings::save` does.
    pub fn set(&self, key: &str, value: &str) {
        self.conn
            .execute(
                "INSERT INTO setting (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, serde_json::to_string(value).unwrap()],
            )
            .unwrap();
    }

    /// `git status --porcelain` of the main clone plus its HEAD and branch.
    pub fn clone_state(&self) -> (String, String, String) {
        (
            sh_git(
                &self.clone,
                &["status", "--porcelain", "--untracked-files=all"],
            ),
            sh_git(&self.clone, &["rev-parse", "HEAD"]),
            sh_git(&self.clone, &["rev-parse", "--abbrev-ref", "HEAD"]),
        )
    }

    /// Every `worktree` row: (pr_id, path, branch, head_sha, removed_at).
    #[allow(clippy::type_complexity)]
    pub fn rows(
        &self,
    ) -> Vec<(
        Option<String>,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
    )> {
        self.conn
            .prepare("SELECT pr_id, path, branch, head_sha, removed_at FROM worktree ORDER BY id")
            .unwrap()
            .query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
