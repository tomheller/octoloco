//! I1, I2 (#8): table-driven tests for the pure `derive()` engine, the
//! `pr_derived` recompute, and the inbox list/count queries.

use rusqlite::Connection;

use super::derive::{
    Bucket, Check, Derived, Event, Me, Participant, Pr, Reason, Review, Role, Thread,
    ThreadComment, derive, parse_ts,
};
use super::query::{InboxBucket, InboxCounts, InboxFilter, inbox_counts, inbox_list};
use super::store::{recompute_derived, recompute_hook_at};
use crate::db::detail::{DetailBatch, PrDetail, store_detail_then};
use crate::db::{DbError, open_in_memory};

const T0: &str = "2026-11-10T00:00:00Z";
const T1: &str = "2026-11-10T01:00:00Z";
const T2: &str = "2026-11-10T02:00:00Z";
const T3: &str = "2026-11-10T03:00:00Z";
const NOW: &str = "2026-11-12T00:00:00Z";
const HEAD: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const OLD: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

/// One derive input set, built up by small steps.
#[derive(Clone)]
struct Fx {
    pr: Pr,
    participants: Vec<Participant>,
    reviews: Vec<Review>,
    threads: Vec<Thread>,
    checks: Vec<Check>,
    events: Vec<Event>,
    me: Me,
    now: String,
}

fn fx() -> Fx {
    Fx {
        pr: Pr {
            author_login: Some("alice".into()),
            state: "OPEN".into(),
            is_draft: false,
            head_sha: Some(HEAD.into()),
            review_decision: None,
            mergeable: Some("MERGEABLE".into()),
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
            muted_bots: Vec::new(),
            stale_days: 7,
        },
        now: NOW.into(),
    }
}

fn s(x: &str) -> Option<String> {
    Some(x.to_string())
}

impl Fx {
    fn mine(mut self) -> Self {
        self.pr.author_login = s("Tom");
        self
    }
    fn author(mut self, a: &str) -> Self {
        self.pr.author_login = s(a);
        self
    }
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
    fn team(self, t: &str) -> Self {
        self.part(t, "REVIEW_REQUESTED", true)
    }
    fn review(mut self, by: &str, state: &str, sha: &str, at: &str) -> Self {
        self.reviews.push(Review {
            author_login: s(by),
            state: state.into(),
            commit_sha: s(sha),
            submitted_at: s(at),
        });
        self
    }
    fn reviewed(self, sha: &str) -> Self {
        self.review("tom", "COMMENTED", sha, T1)
    }
    fn thread(mut self, resolved: bool, comments: &[(Option<&str>, &str)]) -> Self {
        self.threads.push(Thread {
            root_author_login: comments.first().and_then(|c| c.0.map(String::from)),
            is_resolved: resolved,
            comments: comments
                .iter()
                .map(|(a, at)| ThreadComment {
                    author_login: a.map(String::from),
                    created_at: (*at).into(),
                })
                .collect(),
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
    fn merge_state(mut self, m: &str) -> Self {
        self.pr.merge_state_status = s(m);
        self
    }
    fn ready(self) -> Self {
        self.decision("APPROVED").ci("SUCCESS").merge_state("CLEAN")
    }
    fn draft(mut self) -> Self {
        self.pr.is_draft = true;
        self
    }
    fn check(mut self, sha: &str, status: &str, conclusion: Option<&str>) -> Self {
        self.checks.push(Check {
            head_sha: sha.into(),
            status: s(status),
            conclusion: conclusion.map(String::from),
        });
        self
    }
    fn event(mut self, kind: &str, actor: Option<&str>, bot: bool, at: &str) -> Self {
        self.events.push(Event {
            kind: kind.into(),
            actor_login: actor.map(String::from),
            actor_is_bot: bot,
            occurred_at: at.into(),
        });
        self
    }
    fn muted(mut self, bots: &[&str]) -> Self {
        self.me.muted_bots = bots.iter().map(|b| b.to_string()).collect();
        self
    }
    fn run(&self) -> Derived {
        derive(
            &self.pr,
            &self.participants,
            &self.reviews,
            &self.threads,
            &self.checks,
            &self.events,
            &self.me,
            &self.now,
        )
    }
}

use Reason::*;

/// (name, inputs, role, every reason in priority order). The primary
/// reason is the first, and the bucket follows from it.
type Case = (&'static str, Fx, Role, Vec<Reason>);

fn check_cases(cases: Vec<Case>) {
    for (name, f, role, reasons) in cases {
        let d = f.run();
        assert_eq!(d.my_role, role, "{name}: role");
        assert_eq!(d.reasons, reasons, "{name}: reasons");
        assert_eq!(d.reason, reasons[0], "{name}: primary");
        assert_eq!(d.bucket, reasons[0].bucket(), "{name}: bucket");
    }
}

fn reviewer_cases() -> Vec<Case> {
    vec![
        // Rule 1.
        (
            "r1 requested, not reviewed",
            fx().requested(),
            Role::Reviewer,
            vec![ReviewRequested],
        ),
        (
            "r1 a pending (unsubmitted) review is not a review",
            fx().requested().review("tom", "PENDING", HEAD, T1),
            Role::Reviewer,
            vec![ReviewRequested],
        ),
        // Rule 2.
        (
            "r2 re-requested after my review",
            fx().requested().reviewed(HEAD),
            Role::Reviewer,
            vec![ReReviewRequested],
        ),
        // Rule 3.
        (
            "r3 new commits since my review",
            fx().reviewed(OLD),
            Role::Reviewer,
            vec![NewCommitsSinceMyReview],
        ),
        (
            "r3 sha compare ignores case",
            fx().reviewed(&HEAD.to_ascii_uppercase()),
            Role::Reviewer,
            vec![AwaitingAuthor],
        ),
        (
            "r3 uses my LATEST review",
            fx().review("tom", "APPROVED", OLD, T1)
                .review("tom", "COMMENTED", HEAD, T2),
            Role::Reviewer,
            vec![AwaitingAuthor],
        ),
        (
            "r3 others' reviews do not count as mine",
            fx().reviewed(HEAD).review("bob", "APPROVED", OLD, T2),
            Role::Reviewer,
            vec![AwaitingAuthor],
        ),
        // Rule 4.
        (
            "r4 reply from someone else in my thread",
            fx().reviewed(HEAD)
                .thread(false, &[(Some("tom"), T1), (Some("alice"), T2)]),
            Role::Reviewer,
            vec![NewRepliesInMyThreads],
        ),
        (
            "r4 I answered last: no new replies",
            fx().reviewed(HEAD).thread(
                false,
                &[(Some("tom"), T1), (Some("alice"), T2), (Some("TOM"), T3)],
            ),
            Role::Reviewer,
            vec![AwaitingAuthor],
        ),
        (
            "r4 a thread someone else started is not mine",
            fx().reviewed(HEAD)
                .thread(false, &[(Some("bob"), T1), (Some("alice"), T2)]),
            Role::Reviewer,
            vec![AwaitingAuthor],
        ),
        (
            "r4 a deleted (ghost) user's reply counts",
            fx().reviewed(HEAD)
                .thread(false, &[(Some("tom"), T1), (None, T2)]),
            Role::Reviewer,
            vec![NewRepliesInMyThreads],
        ),
        // Rule 5.
        (
            "r5 reviewed the head: awaiting author",
            fx().reviewed(HEAD),
            Role::Reviewer,
            vec![AwaitingAuthor],
        ),
        (
            "r5 REVIEWER participant with no stored review",
            fx().part("tom", "REVIEWER", false),
            Role::Reviewer,
            vec![AwaitingAuthor],
        ),
        // Priority conflicts within the reviewer set.
        (
            "r1+r4 requested beats new replies",
            fx().requested()
                .thread(false, &[(Some("tom"), T1), (Some("alice"), T2)]),
            Role::Reviewer,
            vec![ReviewRequested, NewRepliesInMyThreads],
        ),
        (
            "r2+r3 re-request beats new commits",
            fx().requested().reviewed(OLD),
            Role::Reviewer,
            vec![ReReviewRequested, NewCommitsSinceMyReview],
        ),
        (
            "r2+r3+r4 all three, in order",
            fx().requested()
                .reviewed(OLD)
                .thread(false, &[(Some("tom"), T1), (Some("alice"), T2)]),
            Role::Reviewer,
            vec![
                ReReviewRequested,
                NewCommitsSinceMyReview,
                NewRepliesInMyThreads,
            ],
        ),
        (
            "r3+r4 new commits beats new replies",
            fx().reviewed(OLD)
                .thread(false, &[(Some("tom"), T1), (Some("alice"), T2)]),
            Role::Reviewer,
            vec![NewCommitsSinceMyReview, NewRepliesInMyThreads],
        ),
    ]
}

fn author_cases() -> Vec<Case> {
    vec![
        (
            "a1 changes requested",
            fx().mine().decision("CHANGES_REQUESTED"),
            Role::Author,
            vec![ChangesRequested],
        ),
        (
            "a2 CI failure",
            fx().mine().ci("FAILURE"),
            Role::Author,
            vec![CiFailing],
        ),
        (
            "a2 CI error",
            fx().mine().ci("ERROR"),
            Role::Author,
            vec![CiFailing],
        ),
        (
            "a2 CI from a failed check on the head",
            fx().mine().check(HEAD, "COMPLETED", Some("FAILURE")).check(
                HEAD,
                "COMPLETED",
                Some("SUCCESS"),
            ),
            Role::Author,
            vec![CiFailing],
        ),
        (
            "a2 a failed check on an old commit is ignored",
            fx().mine().check(OLD, "COMPLETED", Some("FAILURE")),
            Role::Author,
            vec![AwaitingReviewers],
        ),
        (
            "a2 the rollup wins over check runs",
            fx().mine()
                .ci("SUCCESS")
                .check(HEAD, "COMPLETED", Some("FAILURE")),
            Role::Author,
            vec![AwaitingReviewers],
        ),
        (
            "a3 merge conflict",
            fx().mine().conflicting(),
            Role::Author,
            vec![MergeConflict],
        ),
        (
            "a4 unresolved thread with a reply from someone else",
            fx().mine().thread(false, &[(Some("bob"), T1)]),
            Role::Author,
            vec![UnresolvedThreads],
        ),
        (
            "a4 a resolved thread does not count",
            fx().mine().thread(true, &[(Some("bob"), T1)]),
            Role::Author,
            vec![AwaitingReviewers],
        ),
        (
            "a4 a thread I answered last does not count",
            fx().mine()
                .thread(false, &[(Some("bob"), T1), (Some("tom"), T2)]),
            Role::Author,
            vec![AwaitingReviewers],
        ),
        (
            "a4 a thread with only my comments does not count",
            fx().mine().thread(false, &[(Some("tom"), T1)]),
            Role::Author,
            vec![AwaitingReviewers],
        ),
        (
            "a5 approved, green, clean: ready to merge",
            fx().mine().ready(),
            Role::Author,
            vec![ReadyToMerge],
        ),
        (
            "a5 ready from green check runs",
            fx().mine().decision("APPROVED").merge_state("CLEAN").check(
                HEAD,
                "COMPLETED",
                Some("SUCCESS"),
            ),
            Role::Author,
            vec![ReadyToMerge],
        ),
        (
            "a5 approved and green but BLOCKED is not ready",
            fx().mine()
                .decision("APPROVED")
                .ci("SUCCESS")
                .merge_state("BLOCKED"),
            Role::Author,
            vec![AwaitingReviewers],
        ),
        (
            "a5 approved and clean but CI unknown is not ready",
            fx().mine().decision("APPROVED").merge_state("CLEAN"),
            Role::Author,
            vec![AwaitingReviewers],
        ),
        (
            "a6 my draft",
            fx().mine().draft(),
            Role::Author,
            vec![Draft],
        ),
        (
            "a7 CI pending",
            fx().mine().ci("PENDING"),
            Role::Author,
            vec![CiPending],
        ),
        (
            "a7 CI pending from an in-progress check",
            fx().mine().check(HEAD, "IN_PROGRESS", None),
            Role::Author,
            vec![CiPending],
        ),
        (
            "a7 behind its base",
            fx().mine().merge_state("BEHIND"),
            Role::Author,
            vec![BehindBase],
        ),
        (
            "a8 otherwise awaiting reviewers",
            fx().mine(),
            Role::Author,
            vec![AwaitingReviewers],
        ),
        (
            "a8 author found via the AUTHOR participant row",
            fx().author("someone-else").part("tom", "AUTHOR", false),
            Role::Author,
            vec![AwaitingReviewers],
        ),
        // Priority conflicts within the author set.
        (
            "a1+a2 changes requested beats CI failing",
            fx().mine().decision("CHANGES_REQUESTED").ci("FAILURE"),
            Role::Author,
            vec![ChangesRequested, CiFailing],
        ),
        (
            "a2+a3 CI failing beats conflict",
            fx().mine().ci("FAILURE").conflicting(),
            Role::Author,
            vec![CiFailing, MergeConflict],
        ),
        (
            "a3+a4 conflict beats unresolved threads",
            fx().mine()
                .conflicting()
                .thread(false, &[(Some("bob"), T1)]),
            Role::Author,
            vec![MergeConflict, UnresolvedThreads],
        ),
        (
            "a4+a5 unresolved threads beat ready to merge",
            fx().mine().ready().thread(false, &[(Some("bob"), T1)]),
            Role::Author,
            vec![UnresolvedThreads, ReadyToMerge],
        ),
        (
            "a5+a6 ready to merge beats draft",
            fx().mine().ready().draft(),
            Role::Author,
            vec![ReadyToMerge, Draft],
        ),
        (
            "a6+a7 draft beats CI pending",
            fx().mine().draft().ci("PENDING"),
            Role::Author,
            vec![Draft, CiPending],
        ),
        (
            "a2+a6 CI failing on my draft still needs me",
            fx().mine().draft().ci("FAILURE"),
            Role::Author,
            vec![CiFailing, Draft],
        ),
        (
            "a1..a4+a6 every match listed in order",
            fx().mine()
                .decision("CHANGES_REQUESTED")
                .ci("FAILURE")
                .conflicting()
                .thread(false, &[(Some("bob"), T1)])
                .draft(),
            Role::Author,
            vec![
                ChangesRequested,
                CiFailing,
                MergeConflict,
                UnresolvedThreads,
                Draft,
            ],
        ),
    ]
}

fn both_and_other_cases() -> Vec<Case> {
    vec![
        // BOTH: highest-priority NEEDS_ME across both sets; all matches kept.
        (
            "both review requested beats CI failing",
            fx().mine().team("acme/core").ci("FAILURE"),
            Role::Both,
            vec![ReviewRequested, CiFailing],
        ),
        (
            "both re-request beats changes requested",
            fx().mine()
                .requested()
                .reviewed(HEAD)
                .decision("CHANGES_REQUESTED"),
            Role::Both,
            vec![ReReviewRequested, ChangesRequested],
        ),
        (
            "both changes requested beats new commits",
            fx().mine().reviewed(OLD).decision("CHANGES_REQUESTED"),
            Role::Both,
            vec![ChangesRequested, NewCommitsSinceMyReview],
        ),
        (
            "both merge conflict beats new replies",
            fx().mine()
                .reviewed(HEAD)
                .conflicting()
                .thread(false, &[(Some("tom"), T1), (Some("bob"), T2)]),
            Role::Both,
            vec![MergeConflict, NewRepliesInMyThreads, UnresolvedThreads],
        ),
        (
            "both author NEEDS_ME beats reviewer WAITING",
            fx().mine().reviewed(HEAD).ci("FAILURE"),
            Role::Both,
            vec![CiFailing, AwaitingAuthor],
        ),
        (
            "both reviewer NEEDS_ME beats author WAITING",
            fx().mine().reviewed(OLD).ci("PENDING"),
            Role::Both,
            vec![NewCommitsSinceMyReview, CiPending],
        ),
        (
            "both new commits beats ready to merge",
            fx().mine().reviewed(OLD).ready(),
            Role::Both,
            vec![NewCommitsSinceMyReview, ReadyToMerge],
        ),
        (
            "both nothing needs me: waiting reasons in order",
            fx().mine().part("tom", "REVIEWER", false),
            Role::Both,
            vec![AwaitingReviewers, AwaitingAuthor],
        ),
        (
            "both on my own draft: no new-commits (draft), DRAFT first",
            fx().mine().reviewed(OLD).draft(),
            Role::Both,
            vec![Draft, AwaitingAuthor],
        ),
        // Others' drafts: WAITING / DRAFT, never NEEDS_ME.
        (
            "draft requested of me",
            fx().requested().draft(),
            Role::Reviewer,
            vec![Draft],
        ),
        (
            "draft with new commits and replies",
            fx().reviewed(OLD)
                .draft()
                .thread(false, &[(Some("tom"), T1), (Some("alice"), T2)]),
            Role::Reviewer,
            vec![Draft],
        ),
        ("draft I am not on", fx().draft(), Role::None, vec![Draft]),
        // Uninvolved.
        ("uninvolved", fx(), Role::None, vec![AwaitingReviewers]),
        (
            "assignee only",
            fx().part("tom", "ASSIGNEE", false),
            Role::None,
            vec![AwaitingReviewers],
        ),
        (
            "mentioned only",
            fx().part("tom", "MENTIONED", false),
            Role::None,
            vec![Mentioned],
        ),
        (
            "uninvolved: someone else's red CI is not mine",
            fx().ci("FAILURE")
                .conflicting()
                .decision("CHANGES_REQUESTED"),
            Role::None,
            vec![AwaitingReviewers],
        ),
    ]
}

// --- I1 clause 1 (#8): table-driven tests cover every reason code and priority conflict ---

#[test]
fn i1_c1_reviewer_rules_1_to_5_and_their_conflicts() {
    check_cases(reviewer_cases());
}

#[test]
fn i1_c1_author_rules_1_to_8_and_their_conflicts() {
    check_cases(author_cases());
}

#[test]
fn i1_c1_both_takes_highest_needs_me_and_keeps_all_matches() {
    check_cases(both_and_other_cases());
}

#[test]
fn i1_c1_every_reason_code_is_a_primary_somewhere_in_the_tables() {
    let mut all: Vec<Case> = reviewer_cases();
    all.extend(author_cases());
    all.extend(both_and_other_cases());
    for code in Reason::ALL {
        assert!(
            all.iter().any(|c| c.3[0] == code),
            "{} is never the primary reason in any table",
            code.as_str()
        );
    }
}

#[test]
fn i1_c1_every_needs_me_pair_resolves_by_global_priority() {
    // Each NEEDS_ME code with a fixture that produces exactly it.
    let single: Vec<(Reason, Fx)> = vec![
        (ReviewRequested, fx().requested()),
        (ReReviewRequested, fx().requested().reviewed(HEAD)),
        (ChangesRequested, fx().mine().decision("CHANGES_REQUESTED")),
        (CiFailing, fx().mine().ci("FAILURE")),
        (MergeConflict, fx().mine().conflicting()),
        (NewCommitsSinceMyReview, fx().reviewed(OLD)),
        (
            NewRepliesInMyThreads,
            fx().reviewed(HEAD)
                .thread(false, &[(Some("tom"), T1), (Some("alice"), T2)]),
        ),
        (
            UnresolvedThreads,
            fx().mine().thread(false, &[(Some("bob"), T1)]),
        ),
        (ReadyToMerge, fx().mine().ready()),
    ];
    for (code, f) in &single {
        assert_eq!(f.run().reason, *code, "single {}", code.as_str());
        assert_eq!(f.run().bucket, Bucket::NeedsMe);
    }
    // Merge two fixtures (union of every input) and check the winner.
    let merge = |a: &Fx, b: &Fx| {
        let mut m = a.clone();
        if b.pr.author_login.as_deref() == Some("Tom") {
            m.pr.author_login = s("Tom");
        }
        m.pr.review_decision =
            a.pr.review_decision
                .clone()
                .or(b.pr.review_decision.clone());
        m.pr.ci_state = a.pr.ci_state.clone().or(b.pr.ci_state.clone());
        if b.pr.mergeable.as_deref() == Some("CONFLICTING") {
            m.pr.mergeable = s("CONFLICTING");
        }
        m.pr.merge_state_status =
            a.pr.merge_state_status
                .clone()
                .or(b.pr.merge_state_status.clone());
        m.participants.extend(b.participants.clone());
        m.reviews.extend(b.reviews.clone());
        m.threads.extend(b.threads.clone());
        m
    };
    let mut pairs = 0;
    let mut both = 0;
    for (ca, fa) in &single {
        for (cb, fb) in &single {
            if ca == cb {
                continue;
            }
            let d = merge(fa, fb).run();
            let want = d.reasons.iter().min().copied();
            assert_eq!(Some(d.reason), want, "{} + {}", ca.as_str(), cb.as_str());
            assert_eq!(
                d.bucket,
                Bucket::NeedsMe,
                "{} + {}",
                ca.as_str(),
                cb.as_str()
            );
            // When both codes of the pair match, the higher-priority one wins.
            // (REVIEW_REQUESTED and RE_REVIEW_REQUESTED exclude each other.)
            if d.reasons.contains(ca) && d.reasons.contains(cb) {
                assert_eq!(d.reason, *ca.min(cb), "{} + {}", ca.as_str(), cb.as_str());
                both += 1;
            }
            pairs += 1;
        }
    }
    assert_eq!(pairs, 9 * 8);
    assert!(both >= 50, "only {both} pairs co-occur");
}

#[test]
fn i1_c1_priority_order_and_urgency_match_the_design() {
    let order: Vec<&str> = Reason::ALL.iter().map(|r| r.as_str()).collect();
    assert_eq!(
        order,
        [
            "REVIEW_REQUESTED",
            "RE_REVIEW_REQUESTED",
            "CHANGES_REQUESTED",
            "CI_FAILING",
            "MERGE_CONFLICT",
            "NEW_COMMITS_SINCE_MY_REVIEW",
            "NEW_REPLIES_IN_MY_THREADS",
            "MENTIONED",
            "UNRESOLVED_THREADS",
            "READY_TO_MERGE",
            "DRAFT",
            "CI_PENDING",
            "BEHIND_BASE",
            "AWAITING_REVIEWERS",
            "AWAITING_AUTHOR",
        ]
    );
    for w in Reason::ALL.windows(2) {
        assert!(w[0] < w[1]);
    }
    let needs: Vec<Reason> = Reason::ALL
        .into_iter()
        .filter(|r| r.bucket() == Bucket::NeedsMe)
        .collect();
    assert_eq!(needs.len(), 10);
    // Urgency strictly decreases with priority; WAITING is 0.
    let urg = |f: Fx| f.run().urgency;
    assert!(urg(fx().requested()) > urg(fx().requested().reviewed(HEAD)));
    assert!(urg(fx().mine().decision("CHANGES_REQUESTED")) > urg(fx().mine().ci("FAILURE")));
    assert!(urg(fx().mine().thread(false, &[(Some("bob"), T1)])) > urg(fx().mine().ready()));
    assert!(urg(fx().mine().ready()) > 0);
    assert_eq!(urg(fx().mine()), 0);
    assert_eq!(urg(fx().mine().draft()), 0);
}

#[test]
fn i1_c1_reasons_json_lists_every_match_in_priority_order() {
    let d = fx()
        .mine()
        .team("acme/core")
        .ci("FAILURE")
        .conflicting()
        .run();
    assert_eq!(
        d.reasons_json(),
        r#"["REVIEW_REQUESTED","CI_FAILING","MERGE_CONFLICT"]"#
    );
    let v: Vec<String> = serde_json::from_str(&d.reasons_json()).unwrap();
    assert_eq!(v.len(), 3);
}

#[test]
fn i1_c1_stale_flag_after_stale_days_without_activity() {
    let at = |now: &str, f: Fx| {
        let mut f = f;
        f.now = now.into();
        f.run().is_stale
    };
    let seven = "2026-11-17T00:00:00Z";
    let almost = "2026-11-16T23:59:59Z";
    // (name, now, fixture, stale)
    let cases: Vec<(&str, &str, Fx, bool)> = vec![
        ("fresh", NOW, fx().mine(), false),
        ("exactly 7 days", seven, fx().mine(), true),
        ("one second short", almost, fx().mine(), false),
        (
            "an event 3h after creation: 6d21h idle is not stale",
            seven,
            fx().mine().event("COMMENT", Some("bob"), false, T3),
            false,
        ),
        (
            "an event 1 day before now",
            seven,
            fx().mine()
                .event("COMMENT", Some("bob"), false, "2026-11-16T00:00:00Z"),
            false,
        ),
        (
            "a muted bot's event is not activity",
            seven,
            fx().mine().muted(&["ci-bot[bot]"]).event(
                "COMMENT",
                Some("ci-bot[bot]"),
                true,
                "2026-11-16T00:00:00Z",
            ),
            true,
        ),
        (
            "an unmuted bot's event is activity",
            seven,
            fx().mine()
                .event("COMMENT", Some("ci-bot[bot]"), true, "2026-11-16T00:00:00Z"),
            false,
        ),
        (
            "updatedAt stands in with no detail stored",
            seven,
            {
                let mut f = fx().mine();
                f.pr.remote_updated_at = "2026-11-16T00:00:00Z".into();
                f
            },
            false,
        ),
        (
            "a recent review is activity",
            seven,
            fx().mine()
                .review("bob", "APPROVED", HEAD, "2026-11-16T00:00:00Z"),
            false,
        ),
        (
            "a closed PR is never stale",
            seven,
            {
                let mut f = fx().mine();
                f.pr.state = "CLOSED".into();
                f
            },
            false,
        ),
        (
            "stale_days 0 disables the flag",
            seven,
            {
                let mut f = fx().mine();
                f.me.stale_days = 0;
                f
            },
            false,
        ),
        (
            "stale_days 1",
            "2026-11-11T00:00:00Z",
            {
                let mut f = fx().mine();
                f.me.stale_days = 1;
                f
            },
            true,
        ),
    ];
    for (name, now, f, want) in cases {
        assert_eq!(at(now, f), want, "{name}");
    }
    assert_eq!(parse_ts("1970-01-01T00:00:00Z"), Some(0));
    assert_eq!(parse_ts("2026-11-10T00:00:00.123Z"), parse_ts(T0));
    assert_eq!(parse_ts("2026-13-10T00:00:00Z"), None);
    assert_eq!(parse_ts("garbage"), None);
}

#[test]
fn i1_c1_derive_is_deterministic_and_order_independent() {
    let f = fx()
        .mine()
        .team("acme/core")
        .requested()
        .review("tom", "COMMENTED", OLD, T1)
        .review("tom", "APPROVED", HEAD, T1)
        .review("bob", "CHANGES_REQUESTED", HEAD, T2)
        .thread(false, &[(Some("tom"), T1), (Some("alice"), T2)])
        .thread(false, &[(Some("bob"), T1), (Some("tom"), T1)])
        .check(HEAD, "COMPLETED", Some("SUCCESS"))
        .check(HEAD, "IN_PROGRESS", None)
        .event("COMMIT_PUSHED", Some("alice"), false, T2)
        .event("COMMENT", Some("bot[bot]"), true, T3)
        .conflicting();
    let first = f.run();
    for _ in 0..5 {
        assert_eq!(f.run(), first);
    }
    let mut rev = f.clone();
    rev.participants.reverse();
    rev.reviews.reverse();
    rev.threads.reverse();
    for t in &mut rev.threads {
        t.comments.reverse();
    }
    rev.checks.reverse();
    rev.events.reverse();
    assert_eq!(rev.run(), first);
}

/// A tiny deterministic PRNG for the property test (no extra crates).
struct Lcg(u64);
impl Lcg {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % n
    }
    fn pick<'a>(&mut self, xs: &[&'a str]) -> &'a str {
        xs[self.next(xs.len())]
    }
    fn opt(&mut self, xs: &[&str]) -> Option<String> {
        if self.next(4) == 0 {
            None
        } else {
            Some(self.pick(xs).to_string())
        }
    }
}

#[test]
fn i1_c1_never_needs_me_when_i_am_uninvolved() {
    let others = [
        "alice",
        "bob",
        "carol",
        "dependabot[bot]",
        "Tommy",
        "tom-bot",
    ];
    let teams = ["acme/web", "other/core", "acme/core-x"];
    let roles = [
        "AUTHOR",
        "ASSIGNEE",
        "REVIEW_REQUESTED",
        "REVIEWER",
        "MENTIONED",
    ];
    let times = [T0, T1, T2, T3];
    let shas = [HEAD, OLD];
    let mut rng = Lcg(0x5eed);
    for i in 0..4000 {
        let mut f = fx();
        f.pr.author_login = rng.opt(&others);
        f.pr.is_draft = rng.next(2) == 0;
        f.pr.review_decision = rng.opt(&["APPROVED", "CHANGES_REQUESTED", "REVIEW_REQUIRED"]);
        f.pr.mergeable = rng.opt(&["MERGEABLE", "CONFLICTING", "UNKNOWN"]);
        f.pr.merge_state_status = rng.opt(&["CLEAN", "BLOCKED", "BEHIND", "DIRTY"]);
        f.pr.ci_state = rng.opt(&["SUCCESS", "FAILURE", "ERROR", "PENDING"]);
        for _ in 0..rng.next(4) {
            f = f.part(rng.pick(&others), rng.pick(&roles), false);
        }
        for _ in 0..rng.next(3) {
            f = f.team(rng.pick(&teams));
        }
        // I may be an assignee: still not author or reviewer. (A mention of me
        // is involvement, covered by the I16 tests.)
        if rng.next(3) == 0 {
            f = f.part("tom", "ASSIGNEE", false);
        }
        // Mentions of other people are not mine.
        if rng.next(3) == 0 {
            f = f.part(rng.pick(&others), "MENTIONED", false);
        }
        for _ in 0..rng.next(3) {
            let (by, st, sha, at) = (
                rng.pick(&others),
                rng.pick(&["APPROVED", "COMMENTED"]),
                rng.pick(&shas),
                rng.pick(&times),
            );
            f = f.review(by, st, sha, at);
        }
        for _ in 0..rng.next(3) {
            let a = (Some(rng.pick(&others)), rng.pick(&times));
            let b = (Some(rng.pick(&others)), rng.pick(&times));
            f = f.thread(rng.next(2) == 0, &[a, b]);
        }
        for _ in 0..rng.next(3) {
            let k = rng.pick(&["COMMIT_PUSHED", "COMMENT", "REVIEW_REQUESTED"]);
            let (a, at) = (rng.pick(&others), rng.pick(&times));
            f = f.event(k, Some(a), false, at);
        }
        let d = f.run();
        assert_eq!(d.my_role, Role::None, "case {i}");
        assert_eq!(d.bucket, Bucket::Waiting, "case {i}: {:?}", d.reasons);
        assert!(
            d.reasons.iter().all(|r| r.bucket() == Bucket::Waiting),
            "case {i}"
        );
    }
}

// --- I2 clause 2 (#8): team requests and bot activity are handled ---

#[test]
fn i2_c2_team_review_requests_count_as_requests_to_me() {
    let cases: Vec<Case> = vec![
        (
            "my team requested",
            fx().team("acme/core"),
            Role::Reviewer,
            vec![ReviewRequested],
        ),
        (
            "my team, any case",
            fx().team("ACME/Core"),
            Role::Reviewer,
            vec![ReviewRequested],
        ),
        (
            "my team re-requested after my review",
            fx().team("acme/core").reviewed(HEAD),
            Role::Reviewer,
            vec![ReReviewRequested],
        ),
        (
            "a team I am not in",
            fx().team("acme/web"),
            Role::None,
            vec![AwaitingReviewers],
        ),
        (
            "a prefix of my team",
            fx().team("acme/cor"),
            Role::None,
            vec![AwaitingReviewers],
        ),
        (
            "a user row shaped like my team is not a team",
            fx().part("acme/core", "REVIEW_REQUESTED", false),
            Role::None,
            vec![AwaitingReviewers],
        ),
        (
            "a team row equal to my login is not me",
            fx().part("tom", "REVIEW_REQUESTED", true),
            Role::None,
            vec![AwaitingReviewers],
        ),
        (
            "my team on someone's draft",
            fx().team("acme/core").draft(),
            Role::Reviewer,
            vec![Draft],
        ),
        (
            "my team on my own PR makes BOTH",
            fx().mine().team("acme/core").ci("PENDING"),
            Role::Both,
            vec![ReviewRequested, CiPending],
        ),
    ];
    check_cases(cases);
    // With no teams, the same team request is not mine.
    let mut f = fx().team("acme/core");
    f.me.teams.clear();
    assert_eq!(f.run().my_role, Role::None);
    assert_eq!(f.run().bucket, Bucket::Waiting);
}

#[test]
fn i2_c2_bot_activity_counts_unless_the_bot_is_muted() {
    let my_thread = |bot: &str| {
        fx().reviewed(HEAD)
            .thread(false, &[(Some("tom"), T1), (Some(bot), T2)])
    };
    let their_thread = |bot: &str| fx().mine().thread(false, &[(Some(bot), T1)]);
    let cases: Vec<Case> = vec![
        (
            "unmuted bot reply in my thread",
            my_thread("renovate[bot]"),
            Role::Reviewer,
            vec![NewRepliesInMyThreads],
        ),
        (
            "muted bot reply in my thread",
            my_thread("renovate[bot]").muted(&["renovate[bot]"]),
            Role::Reviewer,
            vec![AwaitingAuthor],
        ),
        (
            "muted any case and trimmed",
            my_thread("Renovate[bot]").muted(&[" \tRENOVATE[BOT]\n"]),
            Role::Reviewer,
            vec![AwaitingAuthor],
        ),
        (
            "a blank entry mutes nobody",
            my_thread("renovate[bot]").muted(&["", "  ", "\t"]),
            Role::Reviewer,
            vec![NewRepliesInMyThreads],
        ),
        (
            "muting another bot does not mute this one",
            my_thread("renovate[bot]").muted(&["dependabot[bot]"]),
            Role::Reviewer,
            vec![NewRepliesInMyThreads],
        ),
        (
            "a missing actor is never muted",
            fx().reviewed(HEAD)
                .thread(false, &[(Some("tom"), T1), (None, T2)])
                .muted(&["renovate[bot]", ""]),
            Role::Reviewer,
            vec![NewRepliesInMyThreads],
        ),
        (
            "muted bot after a human reply: human still counts",
            fx().reviewed(HEAD)
                .thread(
                    false,
                    &[(Some("tom"), T1), (Some("bob"), T2), (Some("ci[bot]"), T3)],
                )
                .muted(&["ci[bot]"]),
            Role::Reviewer,
            vec![NewRepliesInMyThreads],
        ),
        (
            "unmuted bot thread on my PR",
            their_thread("lint[bot]"),
            Role::Author,
            vec![UnresolvedThreads],
        ),
        (
            "muted bot thread on my PR",
            their_thread("lint[bot]").muted(&["lint[bot]"]),
            Role::Author,
            vec![AwaitingReviewers],
        ),
        (
            "an unmuted bot pushed after my review",
            fx().reviewed(OLD)
                .event("COMMIT_PUSHED", Some("fmt[bot]"), true, T2),
            Role::Reviewer,
            vec![NewCommitsSinceMyReview],
        ),
        (
            "only a muted bot pushed after my review",
            fx().reviewed(OLD)
                .event("COMMIT_PUSHED", Some("fmt[bot]"), true, T2)
                .event("FORCE_PUSHED", Some("FMT[bot]"), true, T3)
                .muted(&["fmt[bot]"]),
            Role::Reviewer,
            vec![AwaitingAuthor],
        ),
        (
            "a muted bot and a human pushed after my review",
            fx().reviewed(OLD)
                .event("COMMIT_PUSHED", Some("fmt[bot]"), true, T2)
                .event("COMMIT_PUSHED", Some("alice"), false, T3)
                .muted(&["fmt[bot]"]),
            Role::Reviewer,
            vec![NewCommitsSinceMyReview],
        ),
        (
            "a muted bot push before my review does not hide newer commits",
            fx().reviewed(OLD)
                .event("COMMIT_PUSHED", Some("fmt[bot]"), true, T0)
                .muted(&["fmt[bot]"]),
            Role::Reviewer,
            vec![NewCommitsSinceMyReview],
        ),
    ];
    check_cases(cases);
}

// --- I1 clause 3 (#8): inbox_list/inbox_counts return correct buckets on fixtures ---

/// Inserts one PR (its number is taken from the id).
#[allow(clippy::too_many_arguments)]
fn add_pr(
    conn: &Connection,
    id: &str,
    repo: i64,
    author: &str,
    state: &str,
    draft: bool,
    ci: Option<&str>,
    updated: &str,
) {
    conn.execute(
        "INSERT INTO pull_request (node_id, repo_id, number, title, url, author_login, state,
             is_draft, head_sha, ci_state, created_at, remote_updated_at, summary_fetched_at)
         VALUES (?1, ?2, CAST(substr(?1, 2) AS INTEGER), ?1, 'https://example.invalid/' || ?1, ?3, ?4,
             ?5, ?6, ?7, ?8, ?8, ?8)",
        rusqlite::params![id, repo, author, state, draft, HEAD, ci, updated],
    )
    .unwrap();
}

fn add_part(conn: &Connection, pr: &str, login: &str, role: &str, team: bool) {
    conn.execute(
        "INSERT INTO pr_participant (pr_id, login, role, is_team) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![pr, login, role, team],
    )
    .unwrap();
}

fn add_ev(conn: &Connection, id: &str, pr: &str, actor: &str, bot: bool, at: &str) {
    conn.execute(
        "INSERT INTO pr_event (id, pr_id, kind, actor_login, actor_is_bot, occurred_at)
         VALUES (?1, ?2, 'COMMENT', ?3, ?4, ?5)",
        rusqlite::params![id, pr, actor, bot, at],
    )
    .unwrap();
}

fn local(conn: &Connection, pr: &str, disposition: &str, pinned: bool, handled: Option<&str>) {
    conn.execute(
        "INSERT INTO pr_local_state (pr_id, disposition, pinned, handled_until) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![pr, disposition, pinned, handled],
    )
    .unwrap();
}

const ALL_PRS: [&str; 12] = [
    "P01", "P02", "P03", "P04", "P05", "P06", "P07", "P08", "P09", "P10", "P11", "P12",
];

/// The fixture inbox for `tom` (see each line). Derived through the real
/// recompute inside a caller transaction.
fn seeded() -> Connection {
    let mut conn = open_in_memory().unwrap();
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'tom');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'web', 'acme/web');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (2, 1, 'api', 'acme/api');
         INSERT INTO repo (id, org_id, name, full_name, is_ignored) VALUES (3, 1, 'old', 'acme/old', 1);
         INSERT INTO my_team (org_login, team_slug, refreshed_at) VALUES ('acme', 'core', 'x');
         INSERT INTO setting (key, value) VALUES ('muted_bots', '[\" Dependabot[bot] \"]');",
    )
    .unwrap();
    let c = &conn;
    // NEEDS_ME: my PR with red CI.
    add_pr(c, "P01", 1, "Tom", "OPEN", false, Some("FAILURE"), T1);
    // NEEDS_ME, pinned: review requested of me.
    add_pr(c, "P02", 1, "alice", "OPEN", false, None, T0);
    add_part(c, "P02", "tom", "REVIEW_REQUESTED", false);
    local(c, "P02", "INBOX", true, None);
    // NEEDS_ME: my team requested, in repo 2.
    add_pr(c, "P03", 2, "bob", "OPEN", false, None, T2);
    add_part(c, "P03", "acme/core", "REVIEW_REQUESTED", true);
    // WAITING: my PR, nothing to do.
    add_pr(c, "P04", 1, "tom", "OPEN", false, Some("SUCCESS"), T1);
    // WAITING: someone else's draft that asks me.
    add_pr(c, "P05", 2, "bob", "OPEN", true, None, T1);
    add_part(c, "P05", "tom", "REVIEW_REQUESTED", false);
    // DONE, nothing since: Done.
    add_pr(c, "P06", 1, "tom", "OPEN", false, Some("FAILURE"), T1);
    add_ev(c, "E06", "P06", "bob", false, T1);
    local(c, "P06", "DONE", false, Some(T1));
    // DONE, then bob commented: resurfaces into Needs me.
    add_pr(c, "P07", 1, "alice", "OPEN", false, None, T3);
    add_part(c, "P07", "tom", "REVIEW_REQUESTED", false);
    add_ev(c, "E07", "P07", "bob", false, T3);
    local(c, "P07", "DONE", false, Some(T1));
    // DONE, then only a muted bot (any case): stays Done.
    add_pr(c, "P08", 1, "tom", "OPEN", false, Some("PENDING"), T3);
    add_ev(c, "E08", "P08", "dependabot[BOT]", true, T3);
    local(c, "P08", "DONE", false, Some(T1));
    // DONE and pinned, nothing since: Pinned and Done.
    add_pr(c, "P09", 2, "tom", "OPEN", false, None, T1);
    local(c, "P09", "DONE", true, Some(T3));
    // Closed: nowhere.
    add_pr(c, "P10", 1, "tom", "CLOSED", false, Some("FAILURE"), T1);
    // Ignored repo: nowhere.
    add_pr(c, "P11", 3, "tom", "OPEN", false, Some("FAILURE"), T1);
    // DONE, then an unmuted bot commented: resurfaces into Waiting.
    add_pr(c, "P12", 2, "tom", "OPEN", false, Some("PENDING"), T3);
    add_ev(c, "E12", "P12", "renovate[bot]", true, T3);
    local(c, "P12", "DONE", false, Some(T1));
    let ids: Vec<String> = ALL_PRS.iter().map(|s| s.to_string()).collect();
    let tx = conn.transaction().unwrap();
    assert_eq!(recompute_derived(&tx, &ids, "tom", NOW).unwrap(), 12);
    tx.commit().unwrap();
    conn
}

fn ids(conn: &mut Connection, b: InboxBucket) -> Vec<String> {
    inbox_list(conn, "tom", &InboxFilter::bucket(b))
        .unwrap()
        .into_iter()
        .map(|i| i.node_id)
        .collect()
}

#[test]
fn i1_c3_inbox_list_returns_each_bucket() {
    let mut conn = seeded();
    // Pinned first, then urgency (REVIEW_REQUESTED 100 > CI_FAILING 70), then newest.
    assert_eq!(
        ids(&mut conn, InboxBucket::NeedsMe),
        ["P02", "P07", "P03", "P01"]
    );
    assert_eq!(ids(&mut conn, InboxBucket::Pinned), ["P02", "P09"]);
    assert_eq!(ids(&mut conn, InboxBucket::Waiting), ["P12", "P04", "P05"]);
    assert_eq!(ids(&mut conn, InboxBucket::Done), ["P09", "P06", "P08"]);
    let reasons: Vec<(String, String)> =
        inbox_list(&mut conn, "tom", &InboxFilter::bucket(InboxBucket::Waiting))
            .unwrap()
            .into_iter()
            .map(|i| (i.node_id, i.reason))
            .collect();
    assert_eq!(
        reasons,
        [
            ("P12".to_string(), "CI_PENDING".to_string()),
            ("P04".into(), "AWAITING_REVIEWERS".into()),
            ("P05".into(), "DRAFT".into()),
        ]
    );
}

#[test]
fn i1_c3_inbox_counts_match_the_lists() {
    let mut conn = seeded();
    let c = inbox_counts(&mut conn, "tom").unwrap();
    assert_eq!(
        c,
        InboxCounts {
            needs_me: 4,
            pinned: 2,
            waiting: 3,
            done: 3,
            snoozed: 0,
        }
    );
    for (b, n) in [
        (InboxBucket::NeedsMe, c.needs_me),
        (InboxBucket::Pinned, c.pinned),
        (InboxBucket::Waiting, c.waiting),
        (InboxBucket::Done, c.done),
    ] {
        assert_eq!(ids(&mut conn, b).len(), n, "{b:?}");
    }
}

#[test]
fn i1_c3_repo_filter_and_me_case() {
    let mut conn = seeded();
    let f = InboxFilter {
        bucket: InboxBucket::NeedsMe,
        repo_id: Some(2),
    };
    let got: Vec<String> = inbox_list(&mut conn, "TOM", &f)
        .unwrap()
        .into_iter()
        .map(|i| i.node_id)
        .collect();
    assert_eq!(got, ["P03"]);
    assert!(matches!(
        inbox_counts(&mut conn, "  "),
        Err(DbError::MissingMe)
    ));
    assert!(matches!(
        inbox_list(&mut conn, "", &InboxFilter::bucket(InboxBucket::Done)),
        Err(DbError::MissingMe)
    ));
}

#[test]
fn i1_c3_recompute_stores_derived_rows_from_the_db() {
    let conn = seeded();
    let row = |id: &str| -> (String, String, String, Option<String>, i64) {
        conn.query_row(
            "SELECT my_role, bucket, reason, reasons_json, urgency FROM pr_derived WHERE pr_id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .unwrap()
    };
    assert_eq!(row("P03").0, "REVIEWER"); // via my_team
    assert_eq!(row("P03").2, "REVIEW_REQUESTED");
    assert_eq!(row("P01").3.as_deref(), Some(r#"["CI_FAILING"]"#));
    assert_eq!(
        row("P05"),
        (
            "REVIEWER".into(),
            "WAITING".into(),
            "DRAFT".into(),
            Some(r#"["DRAFT"]"#.into()),
            0
        )
    );
}

#[test]
fn i1_c3_recompute_runs_inside_the_callers_transaction() {
    let mut conn = seeded();
    conn.execute("DELETE FROM pr_derived", []).unwrap();
    let all: Vec<String> = ALL_PRS.iter().map(|s| s.to_string()).collect();
    // Rolled back with the caller's transaction: nothing stays.
    {
        let tx = conn.transaction().unwrap();
        recompute_derived(&tx, &all, "tom", NOW).unwrap();
        tx.rollback().unwrap();
    }
    let n: i64 = conn
        .query_row("SELECT count(*) FROM pr_derived", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
    // Through store_detail_then's after-hook: committed with the detail.
    let batch = DetailBatch {
        prs: vec![PrDetail {
            pr_node_id: "P02".into(),
            ..PrDetail::default()
        }],
    };
    store_detail_then(&conn, &batch, NOW, recompute_hook_at(NOW.into())).unwrap();
    let got: Vec<String> = conn
        .prepare("SELECT pr_id FROM pr_derived")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(got, ["P02"]);
    // A failing batch rolls the recompute back too.
    conn.execute("DELETE FROM pr_derived", []).unwrap();
    let res = store_detail_then(&conn, &batch, NOW, |tx, ids| {
        recompute_hook_at(NOW.into())(tx, ids)?;
        Err(DbError::MissingMe)
    });
    assert!(res.is_err());
    let n: i64 = conn
        .query_row("SELECT count(*) FROM pr_derived", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
    // Unknown ids are skipped; no viewer stored means the hook writes nothing.
    let tx = conn.transaction().unwrap();
    assert_eq!(
        recompute_derived(&tx, &["NOPE".to_string()], "tom", NOW).unwrap(),
        0
    );
    tx.rollback().unwrap();
    let mut fresh = open_in_memory().unwrap();
    let tx = fresh.transaction().unwrap();
    recompute_hook_at(NOW.into())(&tx, &all).unwrap();
    let n: i64 = tx
        .query_row("SELECT count(*) FROM pr_derived", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
}

// --- I7 (#108): others' drafts are WAITING / DRAFT, never NEEDS_ME ---

/// Everything that, on a non-draft PR, makes `derive` say NEEDS_ME: the
/// reviewer triggers on someone else's PR, and the author triggers on a PR
/// state (which only count when I am the author).
type Trigger = (&'static str, fn(Fx) -> Fx);

fn reviewer_triggers() -> Vec<Trigger> {
    vec![
        ("review requested of me", |f| f.requested()),
        ("review requested of my team", |f| f.team("acme/core")),
        ("re-requested after my review", |f| {
            f.requested().reviewed(HEAD)
        }),
        ("new commits since my review", |f| f.reviewed(OLD)),
        ("a reply in my thread", |f| {
            f.reviewed(HEAD)
                .thread(false, &[(Some("tom"), T1), (Some("alice"), T2)])
        }),
    ]
}

fn author_triggers() -> Vec<Trigger> {
    vec![
        ("changes requested", |f| f.decision("CHANGES_REQUESTED")),
        ("CI failing", |f| f.ci("FAILURE")),
        ("merge conflict", |f| f.conflicting()),
        ("unresolved thread with a reply", |f| {
            f.thread(false, &[(Some("bob"), T1)])
        }),
        ("ready to merge", |f| f.ready()),
    ]
}

fn assert_draft_waiting(name: &str, f: &Fx) {
    let d = f.run();
    assert_eq!(d.bucket, Bucket::Waiting, "{name}: bucket");
    assert_eq!(d.reason, Draft, "{name}: primary");
    assert_eq!(d.reasons, vec![Draft], "{name}: reasons");
    assert_eq!(d.urgency, 0, "{name}: urgency");
    assert_eq!(d.reasons_json(), r#"["DRAFT"]"#, "{name}: reasons_json");
}

#[test]
fn i7_others_draft_with_no_involvement_is_waiting_draft() {
    let f = fx().draft();
    assert_draft_waiting("uninvolved", &f);
    assert_eq!(f.run().my_role, Role::None);
}

// --- I16: a mention of me or of my team needs me, even on another's draft ---

#[test]
fn i16_a_mention_of_me_or_my_team_needs_me() {
    let me = fx().part("tom", "MENTIONED", false).run();
    assert_eq!(me.bucket, Bucket::NeedsMe);
    assert_eq!(me.reason, Mentioned);
    assert_eq!(me.my_role, Role::None);
    assert_eq!(me.reasons_json(), r#"["MENTIONED"]"#);
    let team = fx().part("acme/core", "MENTIONED", true).run();
    assert_eq!(team.reason, Mentioned, "{:?}", team.reasons);
    assert_eq!(team.bucket, Bucket::NeedsMe);
}

#[test]
fn i16_a_mention_of_someone_else_or_another_team_does_not() {
    let other = fx().part("alice", "MENTIONED", false).run();
    assert_eq!(other.bucket, Bucket::Waiting);
    let team = fx().part("acme/not-mine", "MENTIONED", true).run();
    assert_eq!(team.bucket, Bucket::Waiting);
}

#[test]
fn i16_a_mention_on_someone_elses_draft_still_needs_me() {
    let d = fx().draft().part("tom", "MENTIONED", false).run();
    assert_eq!(d.bucket, Bucket::NeedsMe);
    assert_eq!(d.reasons, vec![Mentioned, Draft]);
    assert!(d.urgency > 0);
}

#[test]
fn i16_a_mention_ranks_below_replies_and_above_unresolved_threads() {
    let d = fx()
        .mine()
        .thread(false, &[(Some("bob"), T1)])
        .part("tom", "MENTIONED", false)
        .run();
    assert_eq!(d.reasons[0], Mentioned, "{:?}", d.reasons);
}

#[test]
fn i7_each_reviewer_trigger_needs_me_unless_the_pr_is_someone_elses_draft() {
    for (name, t) in reviewer_triggers() {
        // Control: the same PR, not a draft, needs me.
        let live = t(fx()).run();
        assert_eq!(live.bucket, Bucket::NeedsMe, "{name}: control");
        // As alice's draft it is WAITING / DRAFT, though I stay a reviewer.
        let f = t(fx().draft());
        assert_draft_waiting(name, &f);
        assert_eq!(f.run().my_role, Role::Reviewer, "{name}: role");
    }
}

#[test]
fn i7_author_triggers_on_someone_elses_draft_never_need_me() {
    for (name, t) in author_triggers() {
        // Control: on my own non-draft PR it needs me.
        let mine = t(fx().mine()).run();
        assert_eq!(mine.bucket, Bucket::NeedsMe, "{name}: control");
        // On alice's draft, alone and with a review request of me.
        assert_draft_waiting(name, &t(fx().draft()));
        assert_draft_waiting(name, &t(fx().draft().requested()));
    }
}

#[test]
fn i7_both_triggers_on_my_pr_need_me_but_not_on_someone_elses_draft() {
    // Control: as author and reviewer of my own PR, these need me.
    let both = fx().mine().requested().ci("FAILURE").run();
    assert_eq!(both.my_role, Role::Both);
    assert_eq!(both.bucket, Bucket::NeedsMe);
    // The same signals on alice's draft: WAITING / DRAFT.
    assert_draft_waiting(
        "both signals, alice's draft",
        &fx().draft().requested().ci("FAILURE"),
    );
}

#[test]
fn i7_no_combination_of_triggers_makes_someone_elses_draft_need_me() {
    let all: Vec<Trigger> = reviewer_triggers()
        .into_iter()
        .chain(author_triggers())
        .collect();
    for mask in 0u32..(1 << all.len()) {
        let mut f = fx().draft();
        let mut names = Vec::new();
        for (i, (name, t)) in all.iter().enumerate() {
            if mask & (1 << i) != 0 {
                f = t(f);
                names.push(*name);
            }
        }
        assert_draft_waiting(&format!("draft + [{}]", names.join(", ")), &f);
    }
}

#[test]
fn a_pr_behind_its_base_is_a_quiet_waiting_note_not_needs_me() {
    let me = Me {
        login: "tom".into(),
        ..Default::default()
    };
    let pr = |status: &str, mergeable: &str, draft: bool| Pr {
        author_login: Some("tom".into()),
        state: "OPEN".into(),
        is_draft: draft,
        merge_state_status: Some(status.into()),
        mergeable: Some(mergeable.into()),
        ..Default::default()
    };
    let d = derive(
        &pr("BEHIND", "MERGEABLE", false),
        &[],
        &[],
        &[],
        &[],
        &[],
        &me,
        "2026-01-02T00:00:00Z",
    );
    assert_eq!(d.reason, Reason::BehindBase);
    assert_eq!(d.bucket, Bucket::Waiting);
    // A conflict outranks it, and clean PRs never get it.
    let c = derive(
        &pr("BEHIND", "CONFLICTING", false),
        &[],
        &[],
        &[],
        &[],
        &[],
        &me,
        "2026-01-02T00:00:00Z",
    );
    assert_eq!(c.reason, Reason::MergeConflict);
    assert!(!c.reasons.contains(&Reason::BehindBase));
    let k = derive(
        &pr("CLEAN", "MERGEABLE", false),
        &[],
        &[],
        &[],
        &[],
        &[],
        &me,
        "2026-01-02T00:00:00Z",
    );
    assert_eq!(k.reason, Reason::AwaitingReviewers);
}
