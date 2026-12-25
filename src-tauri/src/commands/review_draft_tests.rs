//! U62 to U65: waiting comments through a push, and what a submit sends.

use std::sync::Mutex;

use serde_json::{Value, json};

use super::*;
use crate::commands::review::{ReviewData, open_review_with};
use crate::gh::client::GhClient;
use crate::gh::review_write::ReviewMutation;
use crate::git::test_repo::{Fixture, PR_ID, PR_NUMBER, sh_git};

struct T {
    f: Fixture,
    db: Arc<Db>,
}

const TEXT: &str = "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\n";

/// The app sends one review at a time, so tests that send take turns.
static SENDS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// A PR that changes line 6 of `code.txt` and adds `pic.png`.
fn setup(tag: &str) -> T {
    let f = Fixture::new(tag);
    let seed = f.dir.join("seed");
    sh_git(&seed, &["checkout", "-q", "main"]);
    std::fs::write(seed.join("code.txt"), TEXT).unwrap();
    sh_git(&seed, &["add", "."]);
    sh_git(&seed, &["commit", "-q", "-m", "x"]);
    sh_git(&seed, &["push", "-q", "origin", "main"]);
    let db = Arc::new(Db::open(&f.dir.join("t.db")).unwrap());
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
            "INSERT INTO pull_request (node_id, repo_id, number, title, url, state, base_ref,
                 author_login, created_at, remote_updated_at, summary_fetched_at)
             VALUES (?1, 1, ?2, 't', 'u', 'OPEN', 'main', 'ann', 't', 't', 't')",
            rusqlite::params![PR_ID, PR_NUMBER],
        )?;
        Ok(())
    })
    .unwrap();
    let t = T { f, db };
    t.push(&TEXT.replace("f\n", "F\n"), "one");
    t
}

impl T {
    fn push(&self, code: &str, pic: &str) -> String {
        let seed = self.f.dir.join("seed");
        sh_git(&seed, &["checkout", "-q", "-B", "side-7", "main"]);
        std::fs::write(seed.join("code.txt"), code).unwrap();
        std::fs::write(seed.join("pic.png"), pic).unwrap();
        let head = self.f_push(&seed);
        self.db
            .write(|c| {
                c.execute("UPDATE pull_request SET head_sha = ?1", [&head])?;
                Ok(())
            })
            .unwrap();
        head
    }
    fn f_push(&self, seed: &Path) -> String {
        sh_git(seed, &["add", "."]);
        sh_git(seed, &["commit", "-q", "-m", "x"]);
        sh_git(
            seed,
            &["push", "-q", "-f", "origin", "HEAD:refs/pull/7/head"],
        );
        sh_git(seed, &["rev-parse", "HEAD"])
    }
    fn open(&self) -> ReviewData {
        open_review_with(&self.db, PR_ID).unwrap()
    }
    fn add(&self, path: &str, anchor: Anchor, body: &str) -> Result<ReviewDraft, ReviewError> {
        let d = self.open();
        let f = d.files.iter().find(|f| f.path == path).unwrap();
        let input = DraftInput {
            path: path.into(),
            old_blob: f.old_blob.clone(),
            new_blob: f.new_blob.clone(),
            anchor,
            body: body.into(),
            reply_to: None,
            private: false,
        };
        add_draft_with(&self.db, PR_ID, &input)
    }
    fn summary(&self, s: &str) {
        self.db.write(|c| store::set_summary(c, PR_ID, s)).unwrap();
    }
    async fn submit(&self, gh: &Src, v: ReviewVerdict) -> Result<(), SubmitError> {
        let head = self.open().head;
        submit_review_with(gh, &self.db, PR_ID.into(), head, v, false).await
    }
}

fn lines(old: bool, a: u32, b: u32) -> Anchor {
    Anchor::Lines {
        start: LineSpot { old, line: a },
        end: LineSpot { old, line: b },
    }
}

const AREA: Area = Area {
    old: false,
    x: 120,
    y: 40,
    width: 200,
    height: 80,
    image_width: 800,
    image_height: 600,
};

/// A GitHub that takes every review, signed in as `login`.
#[derive(Clone)]
struct Src {
    login: &'static str,
    sent: Arc<Mutex<Vec<Value>>>,
}
fn src(login: &'static str) -> Src {
    Src {
        login,
        sent: Arc::default(),
    }
}
impl ClientSource for Src {
    type Client = Src;
    fn primary(&self) -> Src {
        self.clone()
    }
    async fn for_account(&self, _: &str) -> Result<Src, GhError> {
        Err(GhError::NotAuthenticated)
    }
}
impl GhClient for Src {
    async fn auth_status(&self) -> Result<String, GhError> {
        Err(GhError::GhMissing)
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        unreachable!()
    }
    async fn graphql(&self, q: &str, _: &[(&str, &str)]) -> Result<Value, GhError> {
        if q == gh::LOOK_THREAD {
            return Ok(json!({"data": {"viewer": {"login": self.login}, "node": {
                "isResolved": false, "comments": {"nodes": []},
                "pullRequest": {"id": PR_ID, "reviews": {"nodes": []}}}}}));
        }
        if q == gh::LOOK_TALK {
            return Ok(json!({"data": {"viewer": {"login": self.login}, "node": {
                "id": PR_ID, "comments": {"nodes": []}, "reviewRequests": {"nodes": []},
                "latestReviews": {"nodes": [{"author": {"login": "ann", "id": "U_ann"}}]}}}}));
        }
        Ok(json!({"data": {"viewer": {"login": self.login}, "node": {
            "headRefOid": "elsewhere", "reviews": {"nodes": []}, "pending": {"nodes": []}}}}))
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        unreachable!()
    }
    async fn my_teams(&self, _: u32) -> Result<Value, GhError> {
        unreachable!()
    }
    async fn write(&self, op: &ReviewMutation) -> Result<Value, GhError> {
        let input = op.body()["variables"]["input"].clone();
        let n = input["threads"].as_array().map_or(0, Vec::len);
        self.sent.lock().unwrap().push(input);
        Ok(json!({"data": {
            "addPullRequestReview": {"pullRequestReview": {"id": "N", "comments": {"totalCount": n}}},
            "addPullRequestReviewThread": {"thread": {"id": "T"}},
            "addPullRequestReviewThreadReply": {"comment": {"id": "C"}},
            "addComment": {"commentEdge": {"node": {"id": "C"}}},
            "requestReviews": {"pullRequest": {"id": PR_ID}},
            "resolveReviewThread": {"thread": {"isResolved": true}}}}))
    }
}

#[test]
fn comments_are_taken_only_where_github_takes_them() {
    let t = setup("rvd-where");
    // Line 6 changed: 3 to 9 are around it, on both sides.
    let cases = [
        (lines(false, 6, 6), true),
        (lines(true, 6, 6), true),
        (lines(false, 3, 9), true),
        (lines(false, 2, 6), false),
        (lines(false, 6, 10), false),
        (lines(false, 8, 7), false),
        (lines(false, 0, 6), false),
        (
            Anchor::Lines {
                start: LineSpot { old: true, line: 6 },
                end: LineSpot {
                    old: false,
                    line: 6,
                },
            },
            true,
        ),
        (Anchor::File, true),
    ];
    for (a, ok) in cases {
        assert_eq!(t.add("code.txt", a, "x").is_ok(), ok, "{a:?}");
    }
    assert!(t.add("code.txt", Anchor::File, "  \n").is_err());
    assert!(t.add("pic.png", Anchor::Area(AREA), "x").is_ok());
    let wide = Area { x: 700, ..AREA };
    assert!(t.add("pic.png", Anchor::Area(wide), "x").is_err());
}

#[test]
fn a_waiting_comment_moves_with_its_lines_or_says_they_are_gone() {
    let t = setup("rvd-moves");
    let kept = t.add("code.txt", lines(false, 6, 7), "kept").unwrap();
    let old = t.add("code.txt", lines(true, 6, 6), "old").unwrap();
    let lost = t.add("code.txt", lines(false, 8, 8), "lost").unwrap();
    let pic = t.add("pic.png", Anchor::Area(AREA), "pic").unwrap();
    assert!(t.open().drafts.iter().all(|d| d.placed));

    // Two lines more at the top, and line 8 is another one now.
    let code = format!("0\n0\n{}", TEXT.replace("f\n", "F\n").replace("h\n", "H\n"));
    t.push(&code, "two");
    let now = |id: u32| t.open().drafts.into_iter().find(|d| d.id == id).unwrap();
    assert_eq!(
        (now(kept.id).anchor, now(kept.id).placed),
        (lines(false, 8, 9), true)
    );
    assert_eq!(
        (now(old.id).anchor, now(old.id).placed),
        (lines(true, 6, 6), true)
    );
    assert!(!now(lost.id).placed && !now(pic.id).placed);

    // On the file it can be sent again.
    let file = serde_json::to_string(&Anchor::File).unwrap();
    t.db.write(|c| store::update_draft(c, PR_ID, lost.id, "lost", Some(&file), "t"))
        .unwrap();
    assert!(now(lost.id).placed);
    t.db.write(|c| store::delete_draft(c, PR_ID, lost.id))
        .unwrap();
    assert_eq!(t.open().drafts.len(), 3);
}

#[test]
fn a_suggestion_never_covers_lines_that_changed_since() {
    let t = setup("rvd-suggest");
    let block = "Shorter:\n\n```suggestion\nx\n```";
    let words = t.add("code.txt", lines(false, 5, 7), "words").unwrap();
    let over = t.add("code.txt", lines(false, 5, 7), block).unwrap();
    let kept = t.add("code.txt", lines(false, 7, 8), block).unwrap();
    // The line in the middle changed, the ones at both ends did not.
    t.push(&format!("0\n{}", TEXT.replace("f\n", "FF\n")), "two");
    let now = |id: u32| t.open().drafts.into_iter().find(|d| d.id == id).unwrap();
    assert!(now(words.id).placed);
    assert!(!now(over.id).placed);
    assert_eq!(
        (now(kept.id).anchor, now(kept.id).placed),
        (lines(false, 8, 9), true)
    );
    assert!(!suggests("a ```suggestion``` in words") && !suggests("``suggestion"));
}

#[tokio::test]
async fn a_submitted_review_carries_everything_and_clears_it() {
    let _turn = SENDS.lock().await;
    let t = setup("rvd-submit");
    let gh = src("Tom");
    t.add("code.txt", lines(false, 6, 7), "why?").unwrap();
    t.add("pic.png", Anchor::Area(AREA), "too dark").unwrap();
    t.summary("  Nearly there \n");
    assert_eq!(t.open().summary, "  Nearly there \n");

    // GitHub has a newer commit: said before anything is sent.
    assert_eq!(
        t.submit(&gh, ReviewVerdict::RequestChanges).await,
        Err(SubmitError::Moved)
    );
    assert!(gh.sent.lock().unwrap().is_empty());
    assert_eq!(t.open().drafts.len(), 2);

    let head = t.open().head;
    let v = ReviewVerdict::RequestChanges;
    let r = submit_review_with(&gh, &t.db, PR_ID.into(), head.clone(), v, true).await;
    assert_eq!(r, Ok(()));
    let sent = gh.sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 3);
    assert_eq!(
        sent[0]["threads"],
        json!([{"path": "code.txt", "body": "why?", "startLine": 6, "startSide": "RIGHT", "line": 7, "side": "RIGHT"}])
    );
    assert_eq!(
        sent[1]["body"],
        "**Marked area of the new version:** 200 × 80 px at 120, 40 (image 800 × 600 px)\n\ntoo dark"
    );
    assert_eq!(
        (sent[2]["body"].as_str(), sent[2]["event"].as_str()),
        (Some("Nearly there"), Some("REQUEST_CHANGES"))
    );
    let d = t.open();
    assert!(d.drafts.is_empty() && d.summary.is_empty());
    assert_eq!(d.mark.unwrap().head, head);
}

#[tokio::test]
async fn a_review_that_cannot_be_sent_keeps_every_word() {
    let _turn = SENDS.lock().await;
    let t = setup("rvd-refuse");
    let gh = src("tom");
    let any = |v| submit_review_with(&gh, &t.db, PR_ID.into(), t.open().head, v, true);
    assert_eq!(any(ReviewVerdict::Comment).await, Err(SubmitError::Empty));
    assert_eq!(
        any(ReviewVerdict::RequestChanges).await,
        Err(SubmitError::Empty)
    );

    t.add("code.txt", lines(false, 6, 6), "hm").unwrap();
    t.summary("s");
    let other = src("someone-else");
    let r = submit_review_with(
        &other,
        &t.db,
        PR_ID.into(),
        t.open().head,
        ReviewVerdict::Approve,
        true,
    );
    assert_eq!(r.await, Err(SubmitError::WrongAccount));
    let r = submit_review_with(
        &gh,
        &t.db,
        PR_ID.into(),
        "0".repeat(40),
        ReviewVerdict::Approve,
        true,
    );
    assert_eq!(r.await, Err(SubmitError::Moved));

    t.push(TEXT, "two");
    assert_eq!(
        any(ReviewVerdict::Comment).await,
        Err(SubmitError::Unplaced)
    );
    t.db.write(|c| {
        c.execute("UPDATE pull_request SET author_login = 'Tom'", [])?;
        Ok(())
    })
    .unwrap();
    assert!(t.open().own);
    assert_eq!(any(ReviewVerdict::Approve).await, Err(SubmitError::OwnPr));
    assert!(gh.sent.lock().unwrap().is_empty());
    assert_eq!((t.open().drafts.len(), t.open().summary.as_str()), (1, "s"));
}

#[test]
fn threads_on_github_come_with_their_place() {
    let t = setup("rvd-threads");
    t.db.write(|c| {
        c.execute_batch(&format!(
            "INSERT INTO review_thread (id, pr_id, path, line, start_line, on_old_side, start_on_old_side, is_outdated)
             VALUES ('T1', '{PR_ID}', 'code.txt', 7, 6, 1, 1, 0),
                    ('T2', '{PR_ID}', 'code.txt', 7, NULL, 0, 0, 1),
                    ('T3', '{PR_ID}', 'pic.png', NULL, NULL, 0, 0, 0),
                    ('T4', '{PR_ID}', 'code.txt', 7, NULL, 0, 0, 0);
             INSERT INTO comment (id, pr_id, thread_id, author_login, body_preview, created_at)
             VALUES ('C2', '{PR_ID}', 'T1', 'bob', 'second', '2026-12-02T00:00:00Z'),
                    ('C1', '{PR_ID}', 'T1', 'ann', 'first', '2026-12-01T00:00:00Z'),
                    ('C3', '{PR_ID}', 'T2', 'ann', 'old news', '2026-12-01T00:00:00Z'),
                    ('C4', '{PR_ID}', 'T3', 'ann', '{}', '2026-12-01T00:00:00Z');",
            format!("{}\n\ntoo dark", area_line(&AREA)).replace("**", "")
        ))?;
        Ok(())
    })
    .unwrap();
    let th = t.open().threads;
    // T4 has no comment left to show.
    assert_eq!(th.len(), 3);
    assert_eq!(th[0].anchor, lines(true, 6, 7));
    let bodies: Vec<_> = th[0].notes.iter().map(|n| n.body.as_str()).collect();
    assert_eq!(bodies, ["first", "second"]);
    assert_eq!((th[1].anchor, th[1].outdated), (Anchor::File, true));
    assert_eq!(
        (th[2].anchor, th[2].notes[0].body.as_str()),
        (Anchor::Area(AREA), "too dark")
    );
}

#[test]
fn an_area_is_read_from_markdown_as_well() {
    let body = format!("{}\n\ntoo **dark**", area_line(&AREA));
    assert!(body.starts_with("**"));
    assert_eq!(read_area(&body), Some((AREA, "too **dark**")));
}

#[test]
fn other_text_is_not_an_area() {
    for s in [
        "",
        "Marked area of the best version: 1 × 1 px at 0, 0 (image 2 × 2 px)",
        "Marked area of the new version: big",
        "Marked area of the new version: 1 × 1 px at 0 (image 2 × 2 px)",
        "Marked area of the new version: 9 × 1 px at 0, 0 (image 2 × 2 px)",
        "Marked area of the new version: 99999999999 × 1 px at 0, 0 (image 2 × 2 px)",
    ] {
        assert_eq!(read_area(s), None, "{s}");
    }
}

fn with_thread(t: &T) {
    t.db.write(|c| {
        c.execute_batch(&format!(
            "INSERT INTO review_thread (id, pr_id, path, line) VALUES ('T1', '{PR_ID}', 'gone.txt', 7);
             INSERT INTO comment (id, pr_id, thread_id, author_login, body_preview, created_at)
             VALUES ('C1', '{PR_ID}', 'T1', 'ann', 'first', '2026-12-01T00:00:00Z');"
        ))?;
        Ok(())
    })
    .unwrap();
}

fn answer(to: &str, private: bool) -> DraftInput {
    DraftInput {
        path: "gone.txt".into(),
        old_blob: None,
        new_blob: None,
        anchor: Anchor::File,
        body: "Fixed\n".into(),
        reply_to: Some(to.into()),
        private,
    }
}

#[tokio::test]
async fn answers_go_with_the_review_and_private_notes_never_do() {
    let _turn = SENDS.lock().await;
    let t = setup("rvd-reply");
    with_thread(&t);
    // Also in a file the PR no longer changes.
    let a = add_draft_with(&t.db, PR_ID, &answer("T1", false)).unwrap();
    assert!(add_draft_with(&t.db, PR_ID, &answer("T2", false)).is_err());
    let note = t.add("code.txt", lines(false, 6, 6), "ask Bob").unwrap();
    t.db.write(|c| store::set_draft_private(c, PR_ID, note.id, true))
        .unwrap();
    let d = t.open().drafts;
    assert!(d.iter().all(|d| d.placed));
    assert_eq!(d[0].reply_to.as_deref(), Some("T1"));

    let gh = src("tom");
    let head = t.open().head;
    let r = submit_review_with(&gh, &t.db, PR_ID.into(), head, ReviewVerdict::Comment, true).await;
    assert_eq!(r, Ok(()));
    let sent = gh.sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 3);
    assert_eq!(
        sent[1],
        json!({"pullRequestReviewId": "N", "pullRequestReviewThreadId": "T1", "body": "Fixed"})
    );
    assert!(!format!("{sent:?}").contains("ask Bob"));
    let left: Vec<_> = t.open().drafts.iter().map(|d| d.id).collect();
    assert_eq!(left, [note.id]);
    assert_ne!(a.id, note.id);
    // A note alone is nothing to send, even when its lines are gone.
    t.push(TEXT, "two");
    let head = t.open().head;
    let r = submit_review_with(&gh, &t.db, PR_ID.into(), head, ReviewVerdict::Comment, true).await;
    assert_eq!(r, Err(SubmitError::Empty));
}

#[test]
fn an_answer_to_a_thread_that_is_gone_says_so() {
    let t = setup("rvd-reply-gone");
    with_thread(&t);
    let mut d = answer("T1", false);
    d.path = "code.txt".into();
    let a = add_draft_with(&t.db, PR_ID, &d).unwrap();
    t.db.write(|c| {
        c.execute("DELETE FROM review_thread", [])?;
        Ok(())
    })
    .unwrap();
    assert!(!t.open().drafts[0].placed);
    let file = serde_json::to_string(&Anchor::File).unwrap();
    t.db.write(|c| store::update_draft(c, PR_ID, a.id, "x", Some(&file), "t"))
        .unwrap();
    let now = t.open().drafts.remove(0);
    assert_eq!((now.placed, now.reply_to), (true, None));
}

#[tokio::test]
async fn a_thread_is_answered_and_resolved_at_once() {
    let _turn = SENDS.lock().await;
    let t = setup("rvd-now");
    with_thread(&t);
    let gh = src("tom");
    assert_eq!(
        send_reply_with(&gh, &t.db, PR_ID, "T1", " \n").await,
        Err(SubmitError::Empty)
    );
    assert_eq!(
        send_reply_with(&gh, &t.db, PR_ID, "T9", "hi").await,
        Err(SubmitError::Local)
    );
    assert!(gh.sent.lock().unwrap().is_empty());
    assert_eq!(
        send_reply_with(&gh, &t.db, PR_ID, "T1", "hi\n").await,
        Ok(())
    );
    assert_eq!(
        resolve_thread_with(&gh, &t.db, PR_ID, "T1", true).await,
        Ok(())
    );
    assert_eq!(
        *gh.sent.lock().unwrap(),
        [
            json!({"pullRequestReviewThreadId": "T1", "body": "hi"}),
            json!({"threadId": "T1"})
        ]
    );
    assert!(t.open().threads[0].resolved);
}

#[tokio::test]
async fn what_checks_said_last_is_there_when_github_is_not() {
    use crate::commands::ci_notes::{CiNote, ci_notes_with};
    let t = setup("rvd-ci");
    // This stand-in for GitHub knows nothing of checks.
    let gh = src("tom");
    assert_eq!(ci_notes_with(&gh, &t.db, PR_ID).await, Ok(None));
    let note = CiNote {
        check: "lint".into(),
        url: None,
        failure: true,
        path: "code.txt".into(),
        start: 6,
        end: 6,
        title: String::new(),
        message: "no".into(),
    };
    let json = serde_json::to_string(&[&note]).unwrap();
    let head = "a".repeat(40);
    t.db.write(|c| store::set_ci_notes(c, PR_ID, &head, &json))
        .unwrap();
    let got = ci_notes_with(&gh, &t.db, PR_ID).await.unwrap().unwrap();
    assert_eq!((got.head, got.notes), (head, vec![note]));
}

#[tokio::test]
async fn a_comment_goes_out_and_only_on_my_own_pr_can_i_ask_again() {
    let _turn = SENDS.lock().await;
    let t = setup("rvd-talk");
    let gh = src("tom");
    assert_eq!(
        send_comment_with(&gh, &t.db, PR_ID, " \n").await,
        Err(SubmitError::Empty)
    );
    assert_eq!(
        send_comment_with(&gh, &t.db, "PR_gone", "hi").await,
        Err(SubmitError::Local)
    );
    assert_eq!(
        ask_again_with(&gh, &t.db, PR_ID, "ann").await,
        Err(SubmitError::NotAllowed)
    );
    assert!(gh.sent.lock().unwrap().is_empty());
    assert_eq!(send_comment_with(&gh, &t.db, PR_ID, "hi\n").await, Ok(()));
    t.db.write(|c| {
        c.execute("UPDATE pull_request SET author_login = 'Tom'", [])?;
        Ok(())
    })
    .unwrap();
    assert_eq!(ask_again_with(&gh, &t.db, PR_ID, "ann").await, Ok(()));
    assert_eq!(
        *gh.sent.lock().unwrap(),
        [
            json!({"subjectId": PR_ID, "body": "hi"}),
            json!({"pullRequestId": PR_ID, "userIds": ["U_ann"], "union": true})
        ]
    );
}

#[test]
fn what_others_wrote_since_i_read_it_is_new() {
    use crate::commands::detail::get_pr_detail_with;
    let t = setup("rvd-fresh");
    with_thread(&t);
    let add = |id: &str, thread: Option<&str>, who: &str, at: &str| {
        t.db.write(|c| {
            c.execute(
                "INSERT INTO comment (id, pr_id, thread_id, author_login, body, body_preview, created_at)
                 VALUES (?1, ?2, ?3, ?4, 'x', 'x', ?5)",
                rusqlite::params![id, PR_ID, thread, who, at],
            )?;
            Ok(())
        })
        .unwrap();
    };
    let seen = |part: Option<&str>, at: &str| {
        t.db.write(|c| talk::mark_seen(c, PR_ID, part, at)).unwrap();
    };
    // What is new in the conversation, and in the thread.
    let new = || {
        let d = get_pr_detail_with(&t.db, PR_ID).unwrap();
        let said = d.talk.said.into_iter().filter(|s| s.fresh);
        (said.map(|s| s.id).collect::<Vec<_>>(), d.threads[0].fresh)
    };
    add("G1", None, "ann", "2026-12-01T00:00:00Z");
    // Before I ever looked at it nothing is called new.
    assert_eq!(new(), (vec![], 0));
    t.db.write(|c| talk::first_look(c, PR_ID, "2026-12-02T00:00:00Z"))
        .unwrap();
    assert_eq!(new(), (vec![], 0));
    add("G2", None, "ann", "2026-12-03T00:00:00Z");
    add("G3", None, "Tom", "2026-12-03T01:00:00Z");
    add("C2", Some("T1"), "ann", "2026-12-03T00:00:00Z");
    add("C3", Some("T1"), "tom", "2026-12-03T01:00:00Z");
    // Looking at the PR again is not reading it.
    t.db.write(|c| talk::first_look(c, PR_ID, "2026-12-04T00:00:00Z"))
        .unwrap();
    assert_eq!(new(), (vec!["G2".to_string()], 1));
    seen(None, "2026-12-03T00:00:00Z");
    assert_eq!(new(), (vec![], 1));
    seen(Some("T1"), "2026-12-03T00:00:00Z");
    // An older mark never brings anything back.
    seen(Some("T1"), "2026-12-01T00:00:00Z");
    assert_eq!(new(), (vec![], 0));
    assert_eq!(t.open().threads[0].fresh, 0);
    add("C4", Some("T1"), "ann", "2026-12-05T00:00:00Z");
    assert_eq!(t.open().threads[0].fresh, 1);
    assert!(
        t.db.write(|c| talk::mark_seen(c, PR_ID, None, "now"))
            .is_err()
    );
}

#[tokio::test]
async fn u82_a_staged_comment_is_in_no_review_until_it_is_checked() {
    let _turn = SENDS.lock().await;
    let t = setup("staged");
    t.add("code.txt", Anchor::File, "Mine").unwrap();
    let d = t.open();
    let f = d.files.iter().find(|f| f.path == "code.txt").unwrap();
    let input = DraftInput {
        path: f.path.clone(),
        old_blob: f.old_blob.clone(),
        new_blob: f.new_blob.clone(),
        anchor: Anchor::File,
        body: "Theirs".into(),
        reply_to: None,
        private: false,
    };
    keep_draft(&t.db, PR_ID, &input, Some("Helper")).unwrap();
    let sent = |t: &T| {
        let (out, ids, _) = outgoing(&t.db, PR_ID, &d.head, ReviewVerdict::Comment, false).unwrap();
        let bodies: Vec<String> = out.threads.into_iter().map(|t| t.body).collect();
        (bodies, ids)
    };
    assert_eq!(sent(&t), (vec!["Mine".to_string()], vec![1]));
    // Once the review is sent, what was not checked is still there to check.
    t.db.write(|c| {
        let mark = Reviewed {
            head: d.head.clone(),
            at: crate::db::writers::now_iso(),
        };
        store::submitted(c, PR_ID, &[1], "", &mark)
    })
    .unwrap();
    assert_eq!(t.open().drafts.len(), 1);
    assert_eq!(
        outgoing(&t.db, PR_ID, &d.head, ReviewVerdict::Comment, false).unwrap_err(),
        SubmitError::Empty
    );
    t.db.write(|c| store::update_draft(c, PR_ID, 2, "Theirs, checked", None, "t"))
        .unwrap();
    assert_eq!(sent(&t).0, ["Theirs, checked"]);
}
