//! R5: what is sent to submit a review, and what happens when it goes wrong.

use super::allowlist::{WRITE_ARGS, check, check_write};
use super::client::{GhClient, real_write};
use super::error::GhError;
use super::review_write::*;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::VecDeque;

/// Answers calls in order and records every mutation as (name, input).
struct Fake {
    answers: RefCell<VecDeque<Result<Value, GhError>>>,
    sent: RefCell<Vec<(String, Value)>>,
}

impl Fake {
    fn new(answers: Vec<Result<Value, GhError>>) -> Self {
        Self {
            answers: RefCell::new(answers.into()),
            sent: RefCell::default(),
        }
    }
    fn next(&self) -> Result<Value, GhError> {
        self.answers
            .borrow_mut()
            .pop_front()
            .expect("no answer left")
    }
    fn names(&self) -> Vec<String> {
        self.sent.borrow().iter().map(|s| s.0.clone()).collect()
    }
    fn input(&self, i: usize) -> Value {
        self.sent.borrow()[i].1.clone()
    }
}

impl GhClient for Fake {
    async fn auth_status(&self) -> Result<String, GhError> {
        unreachable!()
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        unreachable!()
    }
    async fn graphql(&self, q: &str, _: &[(&str, &str)]) -> Result<Value, GhError> {
        assert!([LOOK, LOOK_THREAD, LOOK_TALK].contains(&q));
        let read = ["api", "graphql", "-f", &format!("query={q}"), "-f", "id=x"].map(String::from);
        assert_eq!(check(&read), Ok(()));
        self.next()
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        unreachable!()
    }
    async fn my_teams(&self, _: u32) -> Result<Value, GhError> {
        unreachable!()
    }
    async fn write(&self, op: &ReviewMutation) -> Result<Value, GhError> {
        let body = op.body();
        let args: Vec<String> = WRITE_ARGS.iter().map(|s| s.to_string()).collect();
        assert_eq!(check_write(&args, &body), Ok(()));
        let q = body["query"].as_str().unwrap();
        let name = q["mutation Octoloco".len()..q.find('(').unwrap()].to_string();
        self.sent
            .borrow_mut()
            .push((name, body["variables"]["input"].clone()));
        self.next()
    }
}

type Answer = Result<Value, GhError>;
/// GitHub's answers, the comments, the outcome and the mutations sent.
type Case<R> = (Vec<Answer>, Vec<OutThread>, R, &'static [&'static str]);
fn seen(mine: &[(&str, &str)]) -> Answer {
    let nodes: Vec<Value> = mine
        .iter()
        .map(|(id, state)| json!({"id": id, "state": state, "viewerDidAuthor": true}))
        .chain([json!({"id": "THEIRS", "state": "APPROVED", "viewerDidAuthor": false})])
        .collect();
    Ok(json!({"data": {"viewer": {"login": "Tom"}, "node": {
        "headRefOid": "h1", "reviews": {"nodes": nodes}, "pending": {"nodes": []}}}}))
}
fn created(n: u64) -> Answer {
    Ok(
        json!({"data": {"addPullRequestReview": {"pullRequestReview":
        {"id": "NEW", "state": "PENDING", "comments": {"totalCount": n}}}}}),
    )
}
fn thread() -> Answer {
    Ok(json!({"data": {"addPullRequestReviewThread": {"thread": {"id": "T"}}}}))
}
fn done() -> Answer {
    Ok(json!({"data": {}}))
}
fn refused(msg: &str) -> Answer {
    Ok(json!({"data": null, "errors": [{"type": "UNPROCESSABLE", "message": msg}]}))
}
fn broken() -> Answer {
    Err(GhError::Network("connection reset".into()))
}
fn at(old: bool, line: u32) -> Spot {
    Spot { old, line }
}
fn on(lines: Option<(Spot, Spot)>) -> OutThread {
    OutThread {
        path: "a.rs".into(),
        body: "@bob why?".into(),
        lines,
    }
}
fn review(threads: Vec<OutThread>) -> OutReview {
    OutReview {
        pr_id: "PR_1".into(),
        head: "h1".into(),
        event: Event::RequestChanges,
        body: "Please look".into(),
        threads,
        replies: vec![],
        anyway: false,
    }
}

#[tokio::test]
async fn a_review_without_comments_is_one_call() {
    let f = Fake::new(vec![seen(&[("OLD", "COMMENTED")]), created(0)]);
    assert_eq!(send(&f, "tom", &review(vec![])).await, Ok(()));
    assert_eq!(f.names(), ["CreateReview"]);
    assert_eq!(
        f.input(0),
        json!({"pullRequestId": "PR_1", "commitOID": "h1", "event": "REQUEST_CHANGES", "body": "Please look"})
    );
    // An approval needs no words, and sends no empty ones.
    let f = Fake::new(vec![seen(&[]), created(0)]);
    let r = OutReview {
        event: Event::Approve,
        body: String::new(),
        ..review(vec![])
    };
    assert_eq!(send(&f, "tom", &r).await, Ok(()));
    assert!(f.input(0).get("body").is_none());
}

#[tokio::test]
async fn comments_are_collected_unsubmitted_and_then_submitted() {
    let f = Fake::new(vec![seen(&[]), created(2), thread(), done()]);
    let r = review(vec![
        on(Some((at(false, 4), at(false, 4)))),
        on(None),
        on(Some((at(true, 7), at(false, 9)))),
    ]);
    assert_eq!(send(&f, "tom", &r).await, Ok(()));
    assert_eq!(f.names(), ["CreateReview", "AddThread", "SubmitReview"]);
    assert_eq!(
        f.input(0),
        json!({"pullRequestId": "PR_1", "commitOID": "h1", "threads": [
            {"path": "a.rs", "body": "@bob why?", "line": 4, "side": "RIGHT"},
            {"path": "a.rs", "body": "@bob why?", "line": 9, "side": "RIGHT", "startLine": 7, "startSide": "LEFT"},
        ]})
    );
    assert_eq!(f.input(1)["subjectType"], "FILE");
    assert_eq!(
        f.input(2),
        json!({"pullRequestReviewId": "NEW", "event": "REQUEST_CHANGES", "body": "Please look"})
    );
}

#[tokio::test]
async fn nothing_is_sent_when_it_should_not_be() {
    let cases = [
        (seen(&[]), "someone-else", "h1", SendError::WrongAccount),
        (
            seen(&[("P", "PENDING")]),
            "tom",
            "h1",
            SendError::PendingThere,
        ),
        (seen(&[]), "tom", "h0", SendError::Moved),
        (broken(), "tom", "h1", SendError::NotSent),
        (
            Err(GhError::NotAuthenticated),
            "tom",
            "h1",
            SendError::NotAllowed,
        ),
        (
            Ok(json!({"data": {"viewer": {"login": "tom"}, "node": null}})),
            "tom",
            "h1",
            SendError::NotSent,
        ),
    ];
    for (answer, login, head, want) in cases {
        let f = Fake::new(vec![answer]);
        let r = OutReview {
            head: head.into(),
            ..review(vec![])
        };
        assert_eq!(send(&f, login, &r).await, Err(want));
        assert!(f.names().is_empty(), "{want:?}");
    }
    let f = Fake::new(vec![seen(&[]), created(0)]);
    let r = OutReview {
        head: "h0".into(),
        anyway: true,
        ..review(vec![])
    };
    assert_eq!(send(&f, "tom", &r).await, Ok(()));
    assert_eq!(f.input(0)["commitOID"], "h0");
}

#[tokio::test]
async fn a_failure_on_the_way_leaves_nothing_behind() {
    let line = || on(Some((at(false, 4), at(false, 4))));
    let cases: Vec<Case<SendError>> = vec![
        // Refused at once: nothing was made.
        (
            vec![refused("Line must be part of the diff")],
            vec![line()],
            SendError::BadPlace,
            &["CreateReview"],
        ),
        (
            vec![refused("Can not approve your own pull request")],
            vec![],
            SendError::OwnPr,
            &["CreateReview"],
        ),
        // A comment went missing without an error.
        (
            vec![created(0), done()],
            vec![line()],
            SendError::BadPlace,
            &["CreateReview", "DeleteReview"],
        ),
        (
            vec![created(0), refused("nope"), done()],
            vec![on(None)],
            SendError::Refused,
            &["CreateReview", "AddThread", "DeleteReview"],
        ),
        (
            vec![created(0), broken(), done()],
            vec![on(None)],
            SendError::NotSent,
            &["CreateReview", "AddThread", "DeleteReview"],
        ),
        (
            vec![created(1), refused("nope"), done()],
            vec![line()],
            SendError::Refused,
            &["CreateReview", "SubmitReview", "DeleteReview"],
        ),
        // It could not be taken back either.
        (
            vec![created(1), refused("nope"), broken()],
            vec![line()],
            SendError::LeftPending,
            &["CreateReview", "SubmitReview", "DeleteReview"],
        ),
    ];
    for (mut answers, threads, want, calls) in cases {
        answers.insert(0, seen(&[]));
        let f = Fake::new(answers);
        assert_eq!(send(&f, "tom", &review(threads)).await, Err(want));
        assert_eq!(f.names(), calls, "{want:?}");
    }
}

#[tokio::test]
async fn an_unknown_outcome_is_looked_up_and_never_sent_again() {
    let line = || vec![on(Some((at(false, 4), at(false, 4))))];
    let cases: Vec<Case<Result<(), SendError>>> = vec![
        (
            vec![
                broken(),
                seen(&[("OLD", "COMMENTED"), ("NEW", "CHANGES_REQUESTED")]),
            ],
            vec![],
            Ok(()),
            &["CreateReview"],
        ),
        (
            vec![broken(), seen(&[("OLD", "COMMENTED")])],
            vec![],
            Err(SendError::NotSent),
            &["CreateReview"],
        ),
        (
            vec![broken(), broken()],
            vec![],
            Err(SendError::Unsure),
            &["CreateReview"],
        ),
        (
            vec![broken(), seen(&[("NEW", "PENDING")]), done()],
            line(),
            Err(SendError::NotSent),
            &["CreateReview", "DeleteReview"],
        ),
        (
            vec![created(1), broken(), seen(&[("NEW", "CHANGES_REQUESTED")])],
            line(),
            Ok(()),
            &["CreateReview", "SubmitReview"],
        ),
        (
            vec![created(1), broken(), seen(&[("NEW", "PENDING")]), done()],
            line(),
            Err(SendError::NotSent),
            &["CreateReview", "SubmitReview", "DeleteReview"],
        ),
    ];
    for (i, (mut answers, threads, want, calls)) in cases.into_iter().enumerate() {
        answers.insert(0, seen(&[("OLD", "COMMENTED")]));
        let f = Fake::new(answers);
        assert_eq!(send(&f, "tom", &review(threads)).await, want, "case {i}");
        assert_eq!(f.names(), calls, "case {i}");
    }
}

#[test]
fn only_the_nine_mutations_pass_and_only_through_their_own_door() {
    let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let good = args(WRITE_ARGS);
    assert!(check(&good).is_err(), "the read path takes no body");
    assert_eq!(MUTATIONS.len(), 9);
    for q in MUTATIONS {
        assert_eq!(
            check_write(&good, &json!({"query": q, "variables": {}})),
            Ok(())
        );
        // The same text is still refused as a read.
        assert!(check(&args(&["api", "graphql", "-f", &format!("query={q}")])).is_err());
    }
    let q = MUTATIONS[0];
    for body in [
        json!({"query": "mutation { mergePullRequest(input: {}) { clientMutationId } }", "variables": {}}),
        json!({"query": format!("{q} "), "variables": {}}),
        json!({"query": q}),
        json!({"query": q, "variables": {}, "operationName": "x"}),
        json!([]),
    ] {
        assert!(check_write(&good, &body).is_err(), "{body}");
    }
    for a in [
        &["api", "graphql", "--input", "file.json"][..],
        &["api", "repos/a/b/pulls/1/merge", "--input", "-"],
        &[
            "api",
            "graphql",
            "--input",
            "-",
            "--hostname",
            "evil.example",
        ],
        &["pr", "merge", "1"],
    ] {
        assert!(check_write(&args(a), &json!({"query": q, "variables": {}})).is_err());
    }
}

#[tokio::test]
async fn the_words_go_through_stdin_to_github_com_only() {
    let dir = std::env::temp_dir().join(format!("octoloco-fake-gh-write-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    crate::testutil::install_fake_gh(&dir);
    std::fs::write(dir.join("stdin"), "").unwrap();
    // gh leaves with 1 on a GraphQL error and still prints the answer.
    std::fs::write(dir.join("out.txt"), r#"{"errors":[{"message":"x"}]}"#).unwrap();
    std::fs::write(dir.join("code"), "1").unwrap();
    struct Env(std::path::PathBuf);
    impl GhClient for Env {
        async fn auth_status(&self) -> Result<String, GhError> {
            unreachable!()
        }
        async fn viewer(&self) -> Result<Value, GhError> {
            unreachable!()
        }
        async fn graphql(&self, _: &str, _: &[(&str, &str)]) -> Result<Value, GhError> {
            seen(&[])
        }
        async fn rate_limit(&self) -> Result<Value, GhError> {
            unreachable!()
        }
        async fn my_teams(&self, _: u32) -> Result<Value, GhError> {
            unreachable!()
        }
        async fn write(&self, op: &ReviewMutation) -> Result<Value, GhError> {
            let path = crate::testutil::path_with(&self.0);
            real_write(op, [("PATH".into(), path)].into()).await
        }
    }
    let got = send(&Env(dir.clone()), "tom", &review(vec![])).await;
    assert_eq!(got, Err(SendError::Refused));
    let argv = std::fs::read_to_string(dir.join("calls.log")).unwrap();
    assert_eq!(
        argv.lines().collect::<Vec<_>>(),
        [
            "api",
            "--hostname",
            "github.com",
            "graphql",
            "--input",
            "-",
            "--END--"
        ]
    );
    let body: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("stdin.log")).unwrap()).unwrap();
    assert_eq!(body["variables"]["input"]["body"], "Please look");
    let _ = std::fs::remove_dir_all(&dir);
}

fn talk(resolved: bool, mine: &[&str], pending: bool) -> Answer {
    let nodes: Vec<Value> = mine
        .iter()
        .map(|id| json!({"id": id, "viewerDidAuthor": true}))
        .chain([json!({"id": "THEIRS", "viewerDidAuthor": false})])
        .collect();
    let waiting: Vec<Value> = pending
        .then(|| json!({"viewerDidAuthor": true}))
        .into_iter()
        .collect();
    Ok(json!({"data": {"viewer": {"login": "Tom"}, "node": {
        "isResolved": resolved, "comments": {"nodes": nodes},
        "pullRequest": {"id": "PR_1", "reviews": {"nodes": waiting}}}}}))
}
fn replied_ok() -> Answer {
    Ok(json!({"data": {"addPullRequestReviewThreadReply": {"comment": {"id": "C"}}}}))
}
fn answer() -> OutReply {
    OutReply {
        thread_id: "T1".into(),
        body: "Done".into(),
    }
}

#[tokio::test]
async fn answers_are_part_of_the_review_or_nothing_is() {
    let r = OutReview {
        replies: vec![answer()],
        ..review(vec![])
    };
    let f = Fake::new(vec![seen(&[]), created(0), replied_ok(), done()]);
    assert_eq!(send(&f, "tom", &r).await, Ok(()));
    assert_eq!(f.names(), ["CreateReview", "Reply", "SubmitReview"]);
    assert!(f.input(0).get("event").is_none());
    assert_eq!(
        f.input(1),
        json!({"pullRequestReviewId": "NEW", "pullRequestReviewThreadId": "T1", "body": "Done"})
    );
    for (bad, want) in [
        (refused("nope"), SendError::Refused),
        (broken(), SendError::NotSent),
        (done(), SendError::Refused),
    ] {
        let f = Fake::new(vec![seen(&[]), created(0), bad, done()]);
        assert_eq!(send(&f, "tom", &r).await, Err(want));
        assert_eq!(f.names(), ["CreateReview", "Reply", "DeleteReview"]);
    }
}

#[tokio::test]
async fn an_answer_alone_is_sent_once_at_most() {
    let cases: Vec<(Vec<Answer>, Result<(), SendError>, usize)> = vec![
        (vec![talk(false, &[], false), replied_ok()], Ok(()), 1),
        // It would vanish into the review started on GitHub.
        (
            vec![talk(false, &[], true)],
            Err(SendError::PendingThere),
            0,
        ),
        (vec![broken()], Err(SendError::NotSent), 0),
        (
            vec![
                talk(false, &["A"], false),
                broken(),
                talk(false, &["A", "B"], false),
            ],
            Ok(()),
            1,
        ),
        (
            vec![
                talk(false, &["A"], false),
                broken(),
                talk(false, &["A"], false),
            ],
            Err(SendError::NotSent),
            1,
        ),
        (
            vec![talk(false, &[], false), broken(), broken()],
            Err(SendError::Unsure),
            1,
        ),
    ];
    for (i, (answers, want, sent)) in cases.into_iter().enumerate() {
        let f = Fake::new(answers);
        assert_eq!(reply(&f, "tom", "PR_1", &answer()).await, want, "case {i}");
        assert_eq!(f.names().len(), sent, "case {i}");
    }
    let f = Fake::new(vec![talk(false, &[], false)]);
    let r = reply(&f, "someone-else", "PR_1", &answer()).await;
    assert_eq!(r, Err(SendError::WrongAccount));
    let f = Fake::new(vec![talk(false, &[], false)]);
    let r = reply(&f, "tom", "PR_2", &answer()).await;
    assert_eq!(r, Err(SendError::Refused));
}

#[tokio::test]
async fn a_thread_is_resolved_and_reopened() {
    let said = |field: &str, on: bool| Ok(json!({"data": {field: {"thread": {"isResolved": on}}}}));
    type Turn = (Vec<Answer>, bool, Result<(), SendError>, Vec<&'static str>);
    let cases: Vec<Turn> = vec![
        (
            vec![talk(false, &[], false), said("resolveReviewThread", true)],
            true,
            Ok(()),
            vec!["Resolve"],
        ),
        (
            vec![talk(true, &[], false), said("unresolveReviewThread", false)],
            false,
            Ok(()),
            vec!["Reopen"],
        ),
        // It is so already.
        (vec![talk(true, &[], false)], true, Ok(()), vec![]),
        (
            vec![talk(false, &[], false), broken(), talk(true, &[], false)],
            true,
            Ok(()),
            vec!["Resolve"],
        ),
        (
            vec![
                talk(false, &[], false),
                Ok(json!({"errors": [{"type": "FORBIDDEN"}]})),
            ],
            true,
            Err(SendError::NotAllowed),
            vec!["Resolve"],
        ),
    ];
    for (i, (answers, on, want, names)) in cases.into_iter().enumerate() {
        let f = Fake::new(answers);
        let got = set_resolved(&f, "tom", "PR_1", "T1", on).await;
        assert_eq!(got, want, "case {i}");
        assert_eq!(f.names(), names, "case {i}");
    }
}

/// GitHub's answers, who asks or is asked, the outcome and how many mutations.
type TalkCase = (Vec<Answer>, &'static str, Result<(), SendError>, usize);

fn pr_talk(mine: &[&str], asked: &[&str]) -> Answer {
    let mine: Vec<Value> = mine
        .iter()
        .map(|id| json!({"id": id, "viewerDidAuthor": true}))
        .chain([json!({"id": "THEIRS", "viewerDidAuthor": false})])
        .collect();
    let asked: Vec<Value> = asked
        .iter()
        .map(|l| json!({"requestedReviewer": {"__typename": "User", "login": l}}))
        .chain([json!({"requestedReviewer": null})])
        .collect();
    Ok(
        json!({"data": {"viewer": {"login": "Tom"}, "node": {"id": "PR_1",
        "comments": {"nodes": mine}, "reviewRequests": {"nodes": asked},
        "latestReviews": {"nodes": [
            {"author": {"__typename": "User", "login": "Bob", "id": "U_bob"}},
            {"author": {"__typename": "Bot", "login": "lint"}}, {"author": null}]}}}}),
    )
}

#[tokio::test]
async fn a_general_comment_is_sent_once_at_most() {
    let sent = || Ok(json!({"data": {"addComment": {"commentEdge": {"node": {"id": "C"}}}}}));
    let cases: Vec<TalkCase> = vec![
        (vec![pr_talk(&["OLD"], &[]), sent()], "tom", Ok(()), 1),
        (
            vec![pr_talk(&[], &[])],
            "eve",
            Err(SendError::WrongAccount),
            0,
        ),
        (vec![broken()], "tom", Err(SendError::NotSent), 0),
        (
            vec![pr_talk(&[], &[]), done()],
            "tom",
            Err(SendError::Unsure),
            1,
        ),
        (
            vec![pr_talk(&[], &[]), refused("The conversation is locked")],
            "tom",
            Err(SendError::Refused),
            1,
        ),
        (
            vec![pr_talk(&["OLD"], &[]), broken(), pr_talk(&["OLD"], &[])],
            "tom",
            Err(SendError::NotSent),
            1,
        ),
        (
            vec![
                pr_talk(&["OLD"], &[]),
                broken(),
                pr_talk(&["OLD", "NEW"], &[]),
            ],
            "tom",
            Ok(()),
            1,
        ),
        (
            vec![pr_talk(&[], &[]), broken(), broken()],
            "tom",
            Err(SendError::Unsure),
            1,
        ),
    ];
    for (i, (answers, login, want, calls)) in cases.into_iter().enumerate() {
        let f = Fake::new(answers);
        assert_eq!(
            comment(&f, login, "PR_1", "Rebased.").await,
            want,
            "case {i}"
        );
        assert_eq!(f.names(), vec!["Comment"; calls], "case {i}");
        if calls > 0 {
            assert_eq!(f.input(0), json!({"subjectId": "PR_1", "body": "Rebased."}));
        }
    }
}

#[tokio::test]
async fn a_reviewer_is_asked_again_and_the_others_stay_asked() {
    let ok = || Ok(json!({"data": {"requestReviews": {"pullRequest": {"id": "PR_1"}}}}));
    let cases: Vec<TalkCase> = vec![
        (vec![pr_talk(&[], &["ann"]), ok()], "bob", Ok(()), 1),
        // Asked already: nothing to send.
        (vec![pr_talk(&[], &["Bob"])], "bob", Ok(()), 0),
        // Only people who reviewed it before.
        (vec![pr_talk(&[], &[])], "zoe", Err(SendError::Refused), 0),
        (vec![pr_talk(&[], &[])], "lint", Err(SendError::Refused), 0),
        (
            vec![pr_talk(&[], &[]), refused("You do not have permission")],
            "bob",
            Err(SendError::NotAllowed),
            1,
        ),
        (
            vec![pr_talk(&[], &[]), broken(), pr_talk(&[], &["bob"])],
            "bob",
            Ok(()),
            1,
        ),
        (
            vec![pr_talk(&[], &[]), broken(), pr_talk(&[], &[])],
            "bob",
            Err(SendError::NotSent),
            1,
        ),
    ];
    for (i, (answers, who, want, calls)) in cases.into_iter().enumerate() {
        let f = Fake::new(answers);
        assert_eq!(ask_again(&f, "tom", "PR_1", who).await, want, "case {i}");
        assert_eq!(f.names(), vec!["AskAgain"; calls], "case {i}");
        if calls > 0 {
            assert_eq!(
                f.input(0),
                json!({"pullRequestId": "PR_1", "userIds": ["U_bob"], "union": true})
            );
        }
    }
}
