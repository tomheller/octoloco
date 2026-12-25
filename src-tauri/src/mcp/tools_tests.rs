//! U82: what an assistant can read and stage, on a PR in a temp repo.

use super::*;
use crate::commands::review::open_review_with;
use crate::commands::review_draft::{StagedNews, staged_news_with};
use crate::git::test_repo::{Fixture, PR_ID, PR_NUMBER, sh_git};

const PR: &str = "example-org/example-repo#7";
const TEXT: &str = "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\n";

struct T {
    f: Fixture,
    db: Db,
}

fn setup(tag: &str) -> T {
    let f = Fixture::new(tag);
    let seed = f.dir.join("seed");
    sh_git(&seed, &["checkout", "-q", "main"]);
    std::fs::write(seed.join("code.txt"), TEXT).unwrap();
    std::fs::write(seed.join("other.txt"), "fn helper() {}\n").unwrap();
    sh_git(&seed, &["add", "."]);
    sh_git(&seed, &["commit", "-q", "-m", "x"]);
    sh_git(&seed, &["push", "-q", "origin", "main"]);
    let db = Db::open(&f.dir.join("t.db")).unwrap();
    db.write(|c| {
        c.execute_batch(
            "INSERT INTO account (id, login) VALUES (1, 'tom');
             INSERT INTO me (id, login) VALUES (1, 'tom');
             INSERT INTO org (id, account_id, login) VALUES (1, 1, 'example-org');",
        )?;
        c.execute(
            "INSERT INTO repo (id, org_id, name, full_name, local_path)
             VALUES (1, 1, 'example-repo', 'example-org/example-repo', ?1)",
            [f.clone.to_str().unwrap()],
        )?;
        c.execute(
            "INSERT INTO pull_request (node_id, repo_id, number, title, body, url, state, base_ref,
                 author_login, created_at, remote_updated_at, summary_fetched_at)
             VALUES (?1, 1, ?2, 'Shout', 'Why it shouts', 'u', 'OPEN', 'main', 'ann', 't', 't', 't')",
            rusqlite::params![PR_ID, PR_NUMBER],
        )?;
        Ok(())
    })
    .unwrap();
    let t = T { f, db };
    t.push(&TEXT.replace("f\n", "F\nF2\n"));
    t
}

impl T {
    fn push(&self, code: &str) -> String {
        let seed = self.f.dir.join("seed");
        sh_git(&seed, &["checkout", "-q", "-B", "side-7", "main"]);
        std::fs::write(seed.join("code.txt"), code).unwrap();
        sh_git(&seed, &["add", "."]);
        sh_git(&seed, &["commit", "-q", "-m", "x"]);
        sh_git(
            &seed,
            &["push", "-q", "-f", "origin", "HEAD:refs/pull/7/head"],
        );
        let head = sh_git(&seed, &["rev-parse", "HEAD"]);
        self.db
            .write(|c| Ok(c.execute("UPDATE pull_request SET head_sha = ?1", [&head])?))
            .unwrap();
        head
    }
    fn call(&self, name: &str, args: Value) -> Out {
        call(&self.db, name, &args, "Helper")
    }
    fn head(&self) -> String {
        review::changed(&self.db, PR_ID).unwrap().head
    }
    fn stage(&self, more: Value) -> Out {
        let mut args =
            json!({ "pr": PR, "head": self.head(), "path": "code.txt", "body": "Too loud" });
        for (k, v) in more.as_object().unwrap() {
            args[k] = v.clone();
        }
        self.call("stage_comment", args)
    }
}

#[test]
fn u82_every_listed_tool_can_be_called_and_none_sends() {
    let listed: Vec<String> = list()
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().into())
        .collect();
    assert_eq!(listed, NAMES);
    let writes: Vec<_> = list()
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["annotations"]["readOnlyHint"] == false)
        .map(|t| t["name"].clone())
        .collect();
    assert_eq!(writes, ["stage_comment", "remove_staged_comment"]);
    // The module that writes to GitHub is not even named here (C4).
    for src in [include_str!("tools.rs"), include_str!("mod.rs")] {
        for word in [
            "review_write",
            "submit_review",
            "send_",
            "gh::",
            "client_for",
        ] {
            assert!(!src.contains(word), "{word}");
        }
    }
}

#[test]
fn u82_a_pr_is_named_either_way() {
    let want = Some(("acme/api".to_string(), 12));
    assert_eq!(parse_pr(" acme/api#12 "), want);
    assert_eq!(
        parse_pr("https://github.com/acme/api/pull/12/files?x=1"),
        want
    );
    for bad in [
        "",
        "12",
        "acme/api",
        "acme/api#x",
        "https://github.com/acme/api/issues/12",
    ] {
        assert_eq!(parse_pr(bad), None, "{bad}");
    }
}

#[test]
fn u82_reads_the_pr_its_diff_and_the_code_around_it() {
    let t = setup("mcp-read");
    let pr = t.call("read_pr", json!({ "pr": PR })).unwrap();
    for part in [
        "\"Shout\" by ann",
        "> Why it shouts",
        &t.head(),
        "code.txt (modified, ",
    ] {
        assert!(pr.contains(part), "{part} in {pr}");
    }
    let diff = t
        .call("read_diff", json!({ "pr": PR, "path": "code.txt" }))
        .unwrap();
    let rows: Vec<&str> = diff.lines().skip(4).collect();
    assert_eq!(
        rows,
        [
            "@@ old line 3, new line 3 @@",
            "     3      3   c",
            "     4      4   d",
            "     5      5   e",
            "     6        - f",
            "            6 + F",
            "            7 + F2",
            "     7      8   g",
            "     8      9   h",
            "     9     10   i",
        ]
    );
    let file = t
        .call("read_file", json!({ "pr": PR, "path": "other.txt" }))
        .unwrap();
    assert_eq!(file, "     1 fn helper() {}\n");
    let found = t
        .call("search_code", json!({ "pr": PR, "text": "helper" }))
        .unwrap();
    assert_eq!(found, "other.txt:1 (definition?): fn helper() {}");
    for path in ["../t.db", "/etc/passwd", "nope.txt"] {
        assert!(
            t.call("read_file", json!({ "pr": PR, "path": path }))
                .is_err()
        );
    }
    // Reading is not the user having looked.
    let looks: i64 = t
        .db
        .read(|c| {
            Ok(c.query_row(
                "SELECT (SELECT count(*) FROM talk_seen) + (SELECT count(*) FROM pr_local_state WHERE last_viewed_at IS NOT NULL)",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(looks, 0);
}

#[test]
fn u82_long_answers_come_in_pages() {
    let rows: Vec<String> = (1..=ROWS + 5).map(|i| i.to_string()).collect();
    let first = page(&rows, None, "from_row").unwrap();
    assert!(first.ends_with("Go on with from_row: 1001.\n"));
    assert_eq!(
        page(&rows, Some(1001), "from_row").unwrap().lines().count(),
        5
    );
    assert!(page(&rows, Some(2000), "from_row").is_err());
    assert_eq!(short("äöü", 2), "äö… (cut)");
}

#[test]
fn u82_a_staged_comment_waits_for_the_user() {
    let t = setup("mcp-stage");
    let said = t
        .stage(json!({ "line": 7, "start_line": 6, "suggestion": "f" }))
        .unwrap();
    assert!(
        said.starts_with("Staged as 1 on code.txt (new line 6 to new line 7)"),
        "{said}"
    );
    let data = open_review_with(&t.db, PR_ID).unwrap();
    let d = &data.drafts[0];
    assert_eq!(d.staged_by.as_deref(), Some("Helper"));
    assert_eq!(d.body, "Too loud\n\n```suggestion\nf\n```");
    let waiting = || get_pr_detail_with(&t.db, PR_ID).unwrap().summary.staged;
    assert_eq!(waiting(), 1);
    let news = |known: &[u32]| staged_news_with(&t.db, PR_ID, &data.head, known).unwrap();
    assert_eq!(news(&[1]), StagedNews::Same);
    assert_eq!(news(&[]), StagedNews::Now(data.drafts.clone()));

    // Checked: it is the user's now, and out of the assistant's reach.
    t.db.write(|c| store::update_draft(c, PR_ID, 1, "Too loud", None, "t"))
        .unwrap();
    assert_eq!(
        open_review_with(&t.db, PR_ID).unwrap().drafts[0].staged_by,
        None
    );
    assert_eq!(news(&[1]), StagedNews::Now(vec![]));
    let list = t.call("list_staged_comments", json!({ "pr": PR })).unwrap();
    assert_eq!(list, "Nothing is waiting for the user's check.");
    assert!(
        t.call("remove_staged_comment", json!({ "pr": PR, "id": 1 }))
            .is_err()
    );

    assert_eq!(waiting(), 0);

    // Taken back; its id is not used again.
    t.stage(json!({})).unwrap();
    assert!(
        t.call("list_staged_comments", json!({ "pr": PR }))
            .unwrap()
            .contains("2: code.txt (whole file), by Helper\n> Too loud")
    );
    t.call("remove_staged_comment", json!({ "pr": PR, "id": 2 }))
        .unwrap();
    assert!(t.stage(json!({})).unwrap().starts_with("Staged as 3 "));
    // Moving it to the file is not checking it; keeping it as a note is.
    let staged = || t.db.read(|c| store::staged_ids(c, PR_ID)).unwrap();
    t.db.write(|c| store::update_draft(c, PR_ID, 3, "x", Some("\"File\""), "t"))
        .unwrap();
    assert_eq!(staged(), [3]);
    t.db.write(|c| store::set_draft_private(c, PR_ID, 3, true))
        .unwrap();
    assert!(staged().is_empty());
}

#[test]
fn u82_staging_refuses_what_would_be_wrong() {
    let t = setup("mcp-refuse");
    for (args, part) in [
        (json!({ "line": 1 }), "no comment on these lines"),
        (
            json!({ "line": 6, "start_line": 7 }),
            "no comment on these lines",
        ),
        (json!({ "start_line": 6 }), "Give line too"),
        (json!({ "body": "  " }), "empty"),
        (json!({ "path": "other.txt" }), "does not change"),
        (json!({ "suggestion": "x" }), "needs line numbers"),
        (
            json!({ "line": 6, "side": "old", "suggestion": "x" }),
            "needs line numbers",
        ),
        (json!({ "head": "abc" }), "Read the file again"),
        (json!({ "pr": "a/b#1" }), "does not have"),
        (json!({ "event": "APPROVE" }), "unknown field"),
    ] {
        let e = t.stage(args.clone()).unwrap_err();
        assert!(e.contains(part), "{args}: {e}");
    }
    // A push since it was read: the lines may be others now.
    let before = t.head();
    t.stage(json!({ "line": 6, "side": "old" })).unwrap();
    let now = t.push(&TEXT.replace("a\n", "A\n"));
    assert!(
        t.stage(json!({ "head": before }))
            .unwrap_err()
            .contains(&now)
    );
    // The view still shows the earlier version, and says so.
    assert_eq!(
        staged_news_with(&t.db, PR_ID, &before, &[]).unwrap(),
        StagedNews::Moved
    );
}

#[test]
fn u82_there_is_an_end_to_staging() {
    let t = setup("mcp-many");
    t.db.write(|c| {
        for _ in 0..MOST_STAGED {
            c.execute("INSERT INTO review_draft (pr_id, path, anchor, body, created_at, updated_at, staged_by) VALUES (?1, 'code.txt', '\"File\"', 'x', 't', 't', 'H')", [PR_ID])?;
        }
        Ok(())
    })
    .unwrap();
    assert!(
        t.stage(json!({}))
            .unwrap_err()
            .contains("wait for the user's check")
    );
}

#[test]
fn u82_the_users_own_words_stay_with_the_user() {
    let t = setup("mcp-own");
    let head = t.head();
    t.db.write(|c| {
        c.execute("INSERT INTO review_draft (pr_id, path, anchor, body, created_at, updated_at, is_private) VALUES (?1, 'code.txt', '\"File\"', 'my secret note', 't', 't', 1)", [PR_ID])?;
        store::set_summary(c, PR_ID, "my unsent summary")
    })
    .unwrap();
    for (tool, args) in [
        ("read_pr", json!({ "pr": PR })),
        ("read_diff", json!({ "pr": PR, "path": "code.txt" })),
        ("list_staged_comments", json!({ "pr": PR })),
    ] {
        let out = t.call(tool, args).unwrap();
        assert!(!out.contains("my "), "{tool}: {out}");
    }
    assert!(!head.is_empty());
}

#[test]
fn u82_a_suggestion_is_fenced_whatever_is_in_it() {
    assert_eq!(with_suggestion("B", ""), "B\n\n```suggestion\n```");
    assert_eq!(
        with_suggestion("B ", "  a\n"),
        "B\n\n```suggestion\n  a\n```"
    );
    assert_eq!(
        with_suggestion("B", "```\nx\n```"),
        "B\n\n````suggestion\n```\nx\n```\n````"
    );
}
