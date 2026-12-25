//! U75 on a temp remote, clone, linked worktree and database.

use std::sync::Mutex;

use serde_json::{Value, json};

use super::*;
use crate::commands::worktree::LaunchError;
use crate::gh::client::GhClient;
use crate::gh::error::GhError;
use crate::git::test_repo::{Fixture, PR_ID, PR_NUMBER, sh_git};

struct T {
    f: Fixture,
    db: Arc<Db>,
    tree: PathBuf,
    path: String,
}

/// The PR's file has five lines; the worktree is at the PR's head.
fn setup(tag: &str) -> T {
    let f = Fixture::new(tag);
    let head = f.push_pr_ref(PR_NUMBER, "one\ntwo\nthree\nfour\nfive");
    sh_git(&f.clone, &["fetch", "-q", "origin", &head]);
    let tree = f.dir.join("tree");
    let t = tree.to_str().unwrap();
    sh_git(&f.clone, &["worktree", "add", "-q", "--detach", t, &head]);
    let files = sh_git(&tree, &["show", "--name-only", "--format=", "HEAD"]);
    let path = files.lines().next().unwrap().to_string();
    std::fs::write(tree.join(&path), "one\ntwo\nthree\nfour\nfive\n").unwrap();
    sh_git(&tree, &["add", "-A"]);
    sh_git(&tree, &["commit", "-q", "--allow-empty", "-m", "text"]);
    let head = sh_git(&tree, &["rev-parse", "HEAD"]);
    let db = Db::open(&f.dir.join("t.db")).unwrap();
    db.write(|c| {
        c.execute_batch(
            "INSERT INTO account (id, login) VALUES (1, 'tom');
             INSERT INTO org (id, account_id, login) VALUES (1, 1, 'example-org');",
        )?;
        c.execute(
            "INSERT INTO repo (id, org_id, name, full_name, local_path)
             VALUES (1, 1, 'example-repo', 'example-org/example-repo', ?1)",
            [f.clone.to_str().unwrap()],
        )?;
        c.execute(
            "INSERT INTO pull_request (node_id, repo_id, number, title, url, state, base_ref,
                 head_sha, created_at, remote_updated_at, summary_fetched_at)
             VALUES (?1, 1, ?2, 't', 'u', 'OPEN', 'main', ?3, 't', 't', 't')",
            rusqlite::params![PR_ID, PR_NUMBER, head],
        )?;
        c.execute(
            "INSERT INTO worktree (repo_id, pr_id, path, created_at) VALUES (1, ?1, ?2, 't')",
            [PR_ID, t],
        )?;
        Ok(())
    })
    .unwrap();
    T {
        f,
        db: Arc::new(db),
        tree,
        path,
    }
}

impl T {
    fn head(&self) -> String {
        sh_git(&self.tree, &["rev-parse", "HEAD"])
    }
    fn text(&self) -> String {
        std::fs::read_to_string(self.tree.join(&self.path)).unwrap()
    }
    fn write(&self, text: &str) {
        std::fs::write(self.tree.join(&self.path), text).unwrap();
    }
    /// GitHub, with one comment suggesting `TWO` for line 2.
    fn gh(&self, over: Value) -> Gh {
        let mut n = json!({"body": "Loud:\n```suggestion\nTWO\n```", "path": self.path,
            "line": 2, "startLine": null, "originalLine": 2, "originalStartLine": null,
            "commit": {"oid": self.head()}, "originalCommit": {"oid": self.head()},
            "pullRequest": {"id": PR_ID}});
        for (k, v) in over.as_object().unwrap() {
            n[k] = v.clone();
        }
        Gh(json!({"data": {"node": n}}))
    }
    async fn apply(&self, gh: &Gh) -> Result<u32, FixError> {
        let r = apply_suggestion_with(gh, &self.db, PR_ID, "C1").await;
        r.map(|a| a.line)
    }
}

#[derive(Clone)]
struct Gh(Value);
impl ClientSource for Gh {
    type Client = Gh;
    fn primary(&self) -> Gh {
        self.clone()
    }
    async fn for_account(&self, _: &str) -> Result<Gh, GhError> {
        Err(GhError::NotAuthenticated)
    }
}
impl GhClient for Gh {
    async fn auth_status(&self) -> Result<String, GhError> {
        Err(GhError::GhMissing)
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        unreachable!()
    }
    async fn graphql(&self, _: &str, _: &[(&str, &str)]) -> Result<Value, GhError> {
        Ok(self.0.clone())
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        unreachable!()
    }
    async fn my_teams(&self, _: u32) -> Result<Value, GhError> {
        unreachable!()
    }
}

#[tokio::test]
async fn a_suggestion_goes_into_the_worktree_and_nowhere_else() {
    let t = setup("fix-apply");
    let before = t.f.clone_state();
    let gh = t.gh(json!({}));
    assert_eq!(t.apply(&gh).await, Ok(2));
    assert_eq!(t.text(), "one\nTWO\nthree\nfour\nfive\n");
    assert_eq!(t.f.clone_state(), before);
    // A second click finds the lines gone.
    assert_eq!(t.apply(&gh).await, Err(FixError::Changed));
    // The user's own edits above it stay.
    t.write("zero\r\none\r\ntwo\r\nthree\r\n");
    assert_eq!(t.apply(&gh).await, Ok(3));
    assert_eq!(t.text(), "zero\r\none\r\nTWO\r\nthree\r\n");
}

#[tokio::test]
async fn an_outdated_comment_is_placed_by_the_lines_it_was_written_on() {
    let t = setup("fix-old");
    let written = t.head();
    t.write("new\none\ntwo\nthree\n");
    sh_git(&t.tree, &["commit", "-q", "-am", "more"]);
    let gh = t.gh(json!({"line": null, "commit": {"oid": t.head()},
        "originalCommit": {"oid": written}}));
    assert_eq!(t.apply(&gh).await, Ok(3));
    assert_eq!(t.text(), "new\none\nTWO\nthree\n");
}

#[tokio::test]
async fn what_cannot_be_applied_changes_nothing() {
    let t = setup("fix-no");
    let text = t.text();
    for (over, want) in [
        (json!({"body": "no"}), FixError::NoSuggestion),
        (
            json!({"pullRequest": {"id": "PR_other"}}),
            FixError::NoSuggestion,
        ),
        (json!({"path": "../clone/README.md"}), FixError::NoFile),
        (json!({"path": "no/such.txt"}), FixError::NoFile),
        (json!({"line": 99, "originalLine": 99}), FixError::Changed),
    ] {
        assert_eq!(t.apply(&t.gh(over.clone())).await, Err(want), "{over}");
    }
    assert_eq!(t.text(), text);
    // The clone itself is never written to (W1), recorded or not.
    let set = |path: &str| {
        t.db.write(|c| {
            c.execute("UPDATE worktree SET path = ?1", [path])?;
            Ok(())
        })
        .unwrap();
    };
    set(t.f.clone.to_str().unwrap());
    assert_eq!(t.apply(&t.gh(json!({}))).await, Err(FixError::NoWorktree));
    set("/no/such/place");
    assert_eq!(t.apply(&t.gh(json!({}))).await, Err(FixError::NoWorktree));
}

#[cfg(unix)]
#[tokio::test]
async fn a_link_out_of_the_worktree_is_not_followed() {
    let t = setup("fix-link");
    let outside = t.f.dir.join("outside.txt");
    std::fs::write(&outside, "one\ntwo\n").unwrap();
    std::fs::remove_file(t.tree.join(&t.path)).unwrap();
    std::os::unix::fs::symlink(&outside, t.tree.join(&t.path)).unwrap();
    let gh = t.gh(json!({}));
    assert_eq!(t.apply(&gh).await, Err(FixError::NoFile));
    assert_eq!(std::fs::read_to_string(outside).unwrap(), "one\ntwo\n");
}

#[tokio::test]
async fn threads_come_with_whole_comments_and_say_what_can_be_applied() {
    let t = setup("fix-full");
    let c = |id: &str, body: &str| json!({"id": id, "body": body, "createdAt": "t", "url": null, "author": null});
    let one = "```suggestion\r\nx\r\n```";
    let gh = Gh(json!({"data": {"node": {"reviewThreads": {"nodes": [
        {"id": "T1", "diffSide": "RIGHT", "startDiffSide": null,
         "comments": {"nodes": [c("C1", one), c("C2", "thanks")]}},
        {"id": "T2", "diffSide": "LEFT", "startDiffSide": null,
         "comments": {"nodes": [c("C3", one)]}},
    ]}}}}));
    let got = full_threads_with(&gh, &t.db, PR_ID).await.unwrap();
    let apply: Vec<Vec<_>> = got
        .iter()
        .map(|t| t.notes.iter().map(|n| n.apply.as_deref()).collect())
        .collect();
    assert_eq!(apply, [vec![Some("C1"), None], vec![None]]);
    assert_eq!(got[0].notes[0].body, "```suggestion\nx\n```");
    let none = Gh(json!({"data": {"node": null}}));
    assert_eq!(
        full_threads_with(&none, &t.db, PR_ID).await,
        Err(FixError::Offline)
    );
}

struct Fake(Mutex<Vec<String>>);
impl Spawner for Fake {
    fn spawn(&self, program: &str, args: &[String]) -> Result<(), LaunchError> {
        let line = format!("{program} {}", args.join(" "));
        self.0.lock().unwrap().push(line);
        Ok(())
    }
}

#[test]
fn the_editor_opens_the_file_in_the_worktree() {
    let t = setup("fix-editor");
    let fake = Fake(Mutex::default());
    let mut s = get_settings_with(&t.db).unwrap();
    s.editor = "code".into();
    crate::commands::settings::set_settings_with(&t.db, &s).unwrap();
    assert_eq!(open_in_editor_with(&t.db, PR_ID, &t.path, 3, &fake), Ok(()));
    assert!(fake.0.lock().unwrap()[0].contains(&t.path));
    let r = open_in_editor_with(&t.db, PR_ID, "gone.txt", 3, &fake);
    assert_eq!(r, Err(FixError::NoFile));
}

#[test]
fn editors_are_told_the_line_in_their_own_way() {
    for (program, want) in [
        ("code", "/w -g /w/a.rs:3"),
        (r"C:\Tools\Code.cmd", "/w -g /w/a.rs:3"),
        ("/usr/bin/zed", "/w /w/a.rs:3"),
        ("idea64.exe", "--line 3 /w/a.rs"),
        ("gvim", "+3 /w/a.rs"),
        ("notepad++.exe", "-n3 /w/a.rs"),
        ("kate", "/w/a.rs"),
    ] {
        assert_eq!(editor_args(program, "/w", "/w/a.rs", 3).join(" "), want);
    }
}

#[test]
fn a_tick_is_kept_until_it_is_taken_away() {
    let t = setup("fix-tick");
    let done = |on: Option<&str>| {
        t.db.write(|c| store::set_thread_done(c, PR_ID, "T1", on))
            .unwrap();
        t.db.read(|c| store::done_threads(c, PR_ID)).unwrap()
    };
    assert_eq!(done(Some("t")), ["T1"]);
    assert_eq!(done(Some("u")), ["T1"]);
    assert!(done(None).is_empty());
}

#[test]
fn a_ticked_thread_opens_again_when_someone_else_answers() {
    let t = setup("fix-answer");
    let say = |id: &str, who: &str, at: &str| {
        t.db.write(|c| {
            c.execute(
                "INSERT INTO comment (id, pr_id, thread_id, author_login, created_at)
                 VALUES (?1, ?2, 'T1', ?3, ?4)",
                [id, PR_ID, who, at],
            )?;
            Ok(())
        })
        .unwrap();
    };
    let tick = |at: &str| {
        t.db.write(|c| store::set_thread_done(c, PR_ID, "T1", Some(at)))
            .unwrap();
    };
    let done = || {
        !t.db
            .read(|c| store::done_threads(c, PR_ID))
            .unwrap()
            .is_empty()
    };
    t.db.write(|c| {
        c.execute("INSERT INTO me (id, login) VALUES (1, 'tom')", [])?;
        c.execute(
            "INSERT INTO review_thread (id, pr_id) VALUES ('T1', ?1)",
            [PR_ID],
        )?;
        Ok(())
    })
    .unwrap();
    say("C1", "bob", "2026-12-01T10:00:00Z");
    tick("2026-12-01T12:00:00Z");
    assert!(done());
    say("C2", "Tom", "2026-12-01T13:00:00Z");
    assert!(done(), "my own answer leaves the tick");
    // Written before the tick, but only synced after it.
    say("C3", "bob", "2026-12-01T11:00:00Z");
    assert!(!done());
    tick("2026-12-01T14:00:00Z");
    assert!(done());
}
