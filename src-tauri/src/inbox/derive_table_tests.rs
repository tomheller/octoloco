//! I5, I6: one table with a row for every reviewer, author and BOTH reason
//! code, the priority conflicts between them, and BOTH's merged `reasons`.
//!
//! Each row names the role it expects, and every reason in priority order;
//! the first is the primary reason. The checks per row: `my_role`,
//! `reason`, `reasons`, `reasons_json`, and the bucket of the primary.

use super::derive::{
    Bucket, Check, Event, Me, Participant, Pr, Reason, Review, Role, Thread, ThreadComment, derive,
};
use Reason::*;

const T0: &str = "2026-11-10T00:00:00Z";
const T1: &str = "2026-11-10T01:00:00Z";
const T2: &str = "2026-11-10T02:00:00Z";
const NOW: &str = "2026-11-11T00:00:00Z";
const HEAD: &str = "head000000000000000000000000000000000000";
const OLD: &str = "old0000000000000000000000000000000000000";

/// One derive input set.
#[derive(Clone)]
struct In {
    pr: Pr,
    participants: Vec<Participant>,
    reviews: Vec<Review>,
    threads: Vec<Thread>,
    checks: Vec<Check>,
    events: Vec<Event>,
    me: Me,
}

fn s(x: &str) -> Option<String> {
    Some(x.to_string())
}

/// Someone else's open PR, mergeable, nothing known about CI.
fn theirs() -> In {
    In {
        pr: Pr {
            author_login: s("alice"),
            state: "OPEN".into(),
            is_draft: false,
            head_sha: s(HEAD),
            review_decision: None,
            mergeable: s("MERGEABLE"),
            merge_state_status: None,
            ci_state: None,
            created_at: T0.into(),
            remote_updated_at: T0.into(),
        },
        participants: Vec::new(),
        reviews: Vec::new(),
        threads: Vec::new(),
        checks: Vec::new(),
        events: Vec::new(),
        me: Me {
            login: "tom".into(),
            teams: vec!["acme/core".into()],
            muted_bots: vec!["ci-bot".into()],
            stale_days: 0,
        },
    }
}

/// My own open PR.
fn mine() -> In {
    let mut i = theirs();
    i.pr.author_login = s("tom");
    i
}

impl In {
    fn part(mut self, login: &str, role: &str, is_team: bool) -> Self {
        self.participants.push(Participant {
            login: login.into(),
            role: role.into(),
            is_team,
        });
        self
    }
    fn requested(self) -> Self {
        self.part("tom", "REVIEW_REQUESTED", false)
    }
    /// My submitted review of `sha` at T1.
    fn reviewed(mut self, sha: &str) -> Self {
        self.reviews.push(Review {
            author_login: s("tom"),
            state: "COMMENTED".into(),
            commit_sha: s(sha),
            submitted_at: s(T1),
        });
        self
    }
    fn thread(mut self, resolved: bool, comments: &[(&str, &str)]) -> Self {
        self.threads.push(Thread {
            root_author_login: comments.first().map(|c| c.0.to_string()),
            is_resolved: resolved,
            comments: comments
                .iter()
                .map(|(a, at)| ThreadComment {
                    author_login: s(a),
                    created_at: (*at).into(),
                })
                .collect(),
        });
        self
    }
    /// A thread I started at T1 with a reply from alice at T2.
    fn replied(self) -> Self {
        self.thread(false, &[("tom", T1), ("alice", T2)])
    }
    fn push_by(mut self, actor: &str) -> Self {
        self.events.push(Event {
            kind: "COMMIT_PUSHED".into(),
            actor_login: s(actor),
            actor_is_bot: actor.ends_with("bot"),
            occurred_at: T2.into(),
        });
        self
    }
    fn check(mut self, status: &str, conclusion: Option<&str>) -> Self {
        self.checks.push(Check {
            head_sha: HEAD.into(),
            status: s(status),
            conclusion: conclusion.map(String::from),
        });
        self
    }
    fn ci(mut self, c: &str) -> Self {
        self.pr.ci_state = s(c);
        self
    }
    fn decision(mut self, d: &str) -> Self {
        self.pr.review_decision = s(d);
        self
    }
    fn conflicting(mut self) -> Self {
        self.pr.mergeable = s("CONFLICTING");
        self
    }
    fn behind(mut self) -> Self {
        self.pr.merge_state_status = s("BEHIND");
        self
    }
    fn ready(mut self) -> Self {
        self.pr.review_decision = s("APPROVED");
        self.pr.ci_state = s("SUCCESS");
        self.pr.merge_state_status = s("CLEAN");
        self
    }
    fn draft(mut self) -> Self {
        self.pr.is_draft = true;
        self
    }
}

struct Case {
    name: &'static str,
    input: In,
    role: Role,
    /// Every expected reason, in priority order; the first is primary.
    reasons: &'static [Reason],
}

fn case(name: &'static str, input: In, role: Role, reasons: &'static [Reason]) -> Case {
    Case {
        name,
        input,
        role,
        reasons,
    }
}

fn table() -> Vec<Case> {
    use Role::{Author, Both, None as Uninvolved, Reviewer};
    vec![
        // Reviewer codes.
        case(
            "reviewer: requested of me",
            theirs().requested(),
            Reviewer,
            &[ReviewRequested],
        ),
        case(
            "reviewer: requested of my team",
            theirs().part("ACME/Core", "REVIEW_REQUESTED", true),
            Reviewer,
            &[ReviewRequested],
        ),
        case(
            "reviewer: requested again after my review",
            theirs().requested().reviewed(HEAD),
            Reviewer,
            &[ReReviewRequested],
        ),
        case(
            "reviewer: new commits since my review",
            theirs().reviewed(OLD),
            Reviewer,
            &[NewCommitsSinceMyReview],
        ),
        case(
            "reviewer: new reply in my thread",
            theirs().reviewed(HEAD).replied(),
            Reviewer,
            &[NewRepliesInMyThreads],
        ),
        case(
            "reviewer: reviewed the head, nothing new",
            theirs().reviewed(HEAD),
            Reviewer,
            &[AwaitingAuthor],
        ),
        case(
            "reviewer: listed as reviewer only",
            theirs().part("tom", "REVIEWER", false),
            Reviewer,
            &[AwaitingAuthor],
        ),
        case(
            "reviewer: pushes after my review were only by a muted bot",
            theirs().reviewed(OLD).push_by("ci-bot"),
            Reviewer,
            &[AwaitingAuthor],
        ),
        case(
            "reviewer: a counted push after my review",
            theirs().reviewed(OLD).push_by("ci-bot").push_by("alice"),
            Reviewer,
            &[NewCommitsSinceMyReview],
        ),
        case(
            "reviewer: my thread already answered by me",
            theirs()
                .reviewed(HEAD)
                .thread(false, &[("tom", T0), ("alice", T1), ("tom", T2)]),
            Reviewer,
            &[AwaitingAuthor],
        ),
        // Reviewer priority conflicts.
        case(
            "reviewer conflict: re-request, new commits and a reply",
            theirs().requested().reviewed(OLD).replied(),
            Reviewer,
            &[
                ReReviewRequested,
                NewCommitsSinceMyReview,
                NewRepliesInMyThreads,
            ],
        ),
        case(
            "reviewer conflict: new commits and a reply",
            theirs().reviewed(OLD).replied(),
            Reviewer,
            &[NewCommitsSinceMyReview, NewRepliesInMyThreads],
        ),
        case(
            "reviewer conflict: request on someone else's draft is WAITING",
            theirs().requested().draft(),
            Reviewer,
            &[Draft],
        ),
        // Author codes.
        case(
            "author: changes requested",
            mine().decision("CHANGES_REQUESTED"),
            Author,
            &[ChangesRequested],
        ),
        case(
            "author: CI failing (rollup)",
            mine().ci("FAILURE"),
            Author,
            &[CiFailing],
        ),
        case(
            "author: CI error (rollup)",
            mine().ci("error"),
            Author,
            &[CiFailing],
        ),
        case(
            "author: CI failing (head checks)",
            mine()
                .check("COMPLETED", Some("SUCCESS"))
                .check("COMPLETED", Some("TIMED_OUT")),
            Author,
            &[CiFailing],
        ),
        case(
            "author: merge conflict",
            mine().conflicting(),
            Author,
            &[MergeConflict],
        ),
        case(
            "author: unresolved thread with a reply",
            mine().thread(false, &[("alice", T1)]),
            Author,
            &[UnresolvedThreads],
        ),
        case(
            "author: resolved thread does not count",
            mine().thread(true, &[("alice", T1)]),
            Author,
            &[AwaitingReviewers],
        ),
        case(
            "author: ready to merge",
            mine().ready(),
            Author,
            &[ReadyToMerge],
        ),
        case("author: my draft", mine().draft(), Author, &[Draft]),
        case(
            "author: CI pending (rollup)",
            mine().ci("PENDING"),
            Author,
            &[CiPending],
        ),
        case(
            "author: CI pending (head checks)",
            mine().check("IN_PROGRESS", None),
            Author,
            &[CiPending],
        ),
        case(
            "author: behind its base",
            mine().behind(),
            Author,
            &[BehindBase],
        ),
        case(
            "author: draft that is also behind keeps Draft first",
            mine().draft().behind(),
            Author,
            &[Draft, BehindBase],
        ),
        case(
            "author: nothing to do",
            mine(),
            Author,
            &[AwaitingReviewers],
        ),
        // Author priority conflicts.
        case(
            "author conflict: changes, CI, conflict and threads",
            mine()
                .decision("CHANGES_REQUESTED")
                .ci("FAILURE")
                .conflicting()
                .thread(false, &[("alice", T1)]),
            Author,
            &[
                ChangesRequested,
                CiFailing,
                MergeConflict,
                UnresolvedThreads,
            ],
        ),
        case(
            "author conflict: ready to merge with an open thread",
            mine().ready().thread(false, &[("alice", T1)]),
            Author,
            &[UnresolvedThreads, ReadyToMerge],
        ),
        case(
            "author conflict: CI failing on a draft",
            mine().draft().ci("FAILURE"),
            Author,
            &[CiFailing, Draft],
        ),
        case(
            "author conflict: draft with CI pending",
            mine().draft().ci("PENDING"),
            Author,
            &[Draft, CiPending],
        ),
        // BOTH: every match, primary is the highest-priority NEEDS_ME.
        case(
            "both: requested and CI failing",
            mine().requested().ci("FAILURE"),
            Both,
            &[ReviewRequested, CiFailing],
        ),
        case(
            "both: author NEEDS_ME beats reviewer WAITING",
            mine().reviewed(HEAD).decision("CHANGES_REQUESTED"),
            Both,
            &[ChangesRequested, AwaitingAuthor],
        ),
        case(
            "both: reviewer NEEDS_ME beats author NEEDS_ME",
            mine().reviewed(OLD).ready(),
            Both,
            &[NewCommitsSinceMyReview, ReadyToMerge],
        ),
        case(
            "both: one thread matches both sides",
            mine().requested().replied(),
            Both,
            &[ReviewRequested, NewRepliesInMyThreads, UnresolvedThreads],
        ),
        case(
            "both: NEEDS_ME beats WAITING on both sides",
            mine().reviewed(HEAD).draft().conflicting(),
            Both,
            &[MergeConflict, Draft, AwaitingAuthor],
        ),
        case(
            "both: only WAITING matches",
            mine().reviewed(HEAD),
            Both,
            &[AwaitingReviewers, AwaitingAuthor],
        ),
        case(
            "both: every reviewer and author NEEDS_ME code at once",
            mine()
                .requested()
                .reviewed(OLD)
                .replied()
                .decision("CHANGES_REQUESTED")
                .ci("FAILURE")
                .conflicting(),
            Both,
            &[
                ReReviewRequested,
                ChangesRequested,
                CiFailing,
                MergeConflict,
                NewCommitsSinceMyReview,
                NewRepliesInMyThreads,
                UnresolvedThreads,
            ],
        ),
        // Uninvolved.
        case(
            "uninvolved: mentioned",
            theirs().part("tom", "MENTIONED", false),
            Uninvolved,
            &[Mentioned],
        ),
        case(
            "uninvolved: not listed",
            theirs(),
            Uninvolved,
            &[AwaitingReviewers],
        ),
    ]
}

fn run(i: &In) -> super::derive::Derived {
    derive(
        &i.pr,
        &i.participants,
        &i.reviews,
        &i.threads,
        &i.checks,
        &i.events,
        &i.me,
        NOW,
    )
}

fn json(reasons: &[Reason]) -> String {
    let codes: Vec<String> = reasons
        .iter()
        .map(|r| format!("\"{}\"", r.as_str()))
        .collect();
    format!("[{}]", codes.join(","))
}

#[test]
fn every_row_derives_its_role_primary_and_reasons() {
    let mut failures = Vec::new();
    for c in table() {
        let d = run(&c.input);
        let want = (c.role, c.reasons[0], c.reasons.to_vec(), json(c.reasons));
        let got = (d.my_role, d.reason, d.reasons.clone(), d.reasons_json());
        if got != want {
            failures.push(format!("{}:\n  want {want:?}\n  got  {got:?}", c.name));
        }
        assert_eq!(d.bucket, d.reason.bucket(), "{}", c.name);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn table_rows_are_listed_in_priority_order() {
    for c in table() {
        let mut sorted = c.reasons.to_vec();
        sorted.sort();
        sorted.dedup();
        assert_eq!(
            sorted, c.reasons,
            "{}: expected reasons out of order",
            c.name
        );
    }
}

#[test]
fn every_reason_code_is_a_primary_in_some_row() {
    let rows = table();
    for r in Reason::ALL {
        assert!(
            rows.iter().any(|c| c.reasons[0] == r),
            "{} has no row where it is the primary reason",
            r.as_str()
        );
    }
}

#[test]
fn table_has_priority_conflicts_for_reviewer_author_and_both() {
    let rows = table();
    for role in [Role::Reviewer, Role::Author, Role::Both] {
        assert!(
            rows.iter().any(|c| c.role == role && c.reasons.len() > 1),
            "no priority conflict row for {}",
            role.as_str()
        );
    }
}

#[test]
fn both_primary_is_highest_needs_me_and_reasons_json_keeps_every_match() {
    for c in table().into_iter().filter(|c| c.role == Role::Both) {
        let d = run(&c.input);
        assert_eq!(d.reasons_json(), json(c.reasons), "{}", c.name);
        let best_needs_me = d
            .reasons
            .iter()
            .copied()
            .filter(|r| r.bucket() == Bucket::NeedsMe)
            .min();
        match best_needs_me {
            Some(r) => {
                assert_eq!(d.reason, r, "{}", c.name);
                assert_eq!(d.bucket, Bucket::NeedsMe, "{}", c.name);
            }
            None => assert_eq!(d.bucket, Bucket::Waiting, "{}", c.name),
        }
    }
    // One literal check of the stored form.
    let d = run(&mine().requested().replied());
    assert_eq!(
        d.reasons_json(),
        r#"["REVIEW_REQUESTED","NEW_REPLIES_IN_MY_THREADS","UNRESOLVED_THREADS"]"#
    );
}

#[test]
fn input_order_does_not_change_any_row() {
    for c in table() {
        let mut rev = c.input.clone();
        rev.participants.reverse();
        rev.reviews.reverse();
        rev.threads.reverse();
        rev.checks.reverse();
        rev.events.reverse();
        assert_eq!(run(&rev), run(&c.input), "{}", c.name);
    }
}
