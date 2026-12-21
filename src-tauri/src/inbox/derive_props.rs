//! Property tests for `derive()` (I4): a PR where I am neither author nor
//! reviewer is never NEEDS_ME.
//!
//! The generators produce arbitrary PRs, participants, reviews, threads,
//! checks and events, drawing logins from a pool that includes my own login
//! in several cases and my teams. Each case is then made "uninvolved" by the
//! spec's definition, independently of `derive`'s code:
//! * I am not the PR author, and no AUTHOR participant is me;
//! * no REVIEW_REQUESTED participant is me or one of my teams;
//! * no REVIEWER participant is me;
//! * no review of mine is submitted (it is PENDING or has no submit time);
//! * no MENTIONED participant is me or one of my teams (a mention of me needs
//!   me, I16).
//!
//! Everything else, including my thread comments, my pushes, ASSIGNEE rows
//! naming me, mentions of others, and requests to teams I am not in, stays.

use super::derive::{
    Bucket, Check, Event, Me, Participant, Pr, Reason, Review, Role, Thread, ThreadComment, derive,
};
use proptest::prelude::*;

const ME: &str = "octo";

fn login() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "octo",
        "OCTO",
        "Octo",
        "alice",
        "Bob",
        "carol",
        "dependabot[bot]",
        "renovate[bot]",
        " octo",
    ])
    .prop_map(String::from)
}

fn team() -> impl Strategy<Value = String> {
    prop::sample::select(vec!["acme/core", "ACME/Core", "acme/web", "other/core"])
        .prop_map(String::from)
}

fn opt<T: std::fmt::Debug + Clone + 'static>(
    s: impl Strategy<Value = T> + 'static,
) -> impl Strategy<Value = Option<T>> {
    prop::option::of(s)
}

fn pick(xs: &'static [&'static str]) -> impl Strategy<Value = String> {
    prop::sample::select(xs.to_vec()).prop_map(String::from)
}

fn ts() -> impl Strategy<Value = String> {
    pick(&[
        "2026-01-01T00:00:00Z",
        "2026-01-02T12:00:00Z",
        "2026-02-01T08:30:00.123Z",
        "2026-03-15T23:59:59Z",
        "2026-06-01T00:00:00Z",
        "",
        "not-a-time",
    ])
}

fn sha() -> impl Strategy<Value = String> {
    pick(&["aaa111", "AAA111", "bbb222", "ccc333"])
}

fn pr() -> impl Strategy<Value = Pr> {
    (
        (
            opt(login()),
            pick(&["OPEN", "open", "CLOSED", "MERGED"]),
            any::<bool>(),
            opt(sha()),
            opt(pick(&[
                "APPROVED",
                "approved",
                "CHANGES_REQUESTED",
                "REVIEW_REQUIRED",
                "",
            ])),
        ),
        (
            opt(pick(&[
                "MERGEABLE",
                "CONFLICTING",
                "conflicting",
                "UNKNOWN",
            ])),
            opt(pick(&["CLEAN", "clean", "BLOCKED", "DIRTY", "UNSTABLE"])),
            opt(pick(&[
                "SUCCESS", "FAILURE", "failure", "ERROR", "PENDING", " ",
            ])),
            ts(),
            ts(),
        ),
    )
        .prop_map(
            |(
                (author_login, state, is_draft, head_sha, review_decision),
                (mergeable, merge_state_status, ci_state, created_at, remote_updated_at),
            )| Pr {
                author_login,
                state,
                is_draft,
                head_sha,
                review_decision,
                mergeable,
                merge_state_status,
                ci_state,
                created_at,
                remote_updated_at,
            },
        )
}

fn role() -> impl Strategy<Value = String> {
    pick(&[
        "AUTHOR",
        "author",
        "ASSIGNEE",
        "REVIEW_REQUESTED",
        "review_requested",
        "REVIEWER",
        "MENTIONED",
    ])
}

fn participant() -> impl Strategy<Value = Participant> {
    prop_oneof![
        (login(), role()).prop_map(|(login, role)| Participant {
            login,
            role,
            is_team: false,
        }),
        (team(), role()).prop_map(|(login, role)| Participant {
            login,
            role,
            is_team: true,
        }),
    ]
}

fn review() -> impl Strategy<Value = Review> {
    (
        opt(login()),
        pick(&[
            "APPROVED",
            "CHANGES_REQUESTED",
            "COMMENTED",
            "DISMISSED",
            "PENDING",
            "pending",
        ]),
        opt(sha()),
        opt(ts()),
    )
        .prop_map(|(author_login, state, commit_sha, submitted_at)| Review {
            author_login,
            state,
            commit_sha,
            submitted_at,
        })
}

fn thread() -> impl Strategy<Value = Thread> {
    (
        opt(login()),
        any::<bool>(),
        prop::collection::vec(
            (opt(login()), ts()).prop_map(|(author_login, created_at)| ThreadComment {
                author_login,
                created_at,
            }),
            0..5,
        ),
    )
        .prop_map(|(root_author_login, is_resolved, comments)| Thread {
            root_author_login,
            is_resolved,
            comments,
        })
}

fn check() -> impl Strategy<Value = Check> {
    (
        sha(),
        opt(pick(&["COMPLETED", "completed", "IN_PROGRESS", "QUEUED"])),
        opt(pick(&[
            "SUCCESS",
            "FAILURE",
            "TIMED_OUT",
            "CANCELLED",
            "NEUTRAL",
            "SKIPPED",
        ])),
    )
        .prop_map(|(head_sha, status, conclusion)| Check {
            head_sha,
            status,
            conclusion,
        })
}

fn event() -> impl Strategy<Value = Event> {
    (
        pick(&[
            "COMMIT_PUSHED",
            "FORCE_PUSHED",
            "REVIEW_REQUESTED",
            "COMMENTED",
            "LABELED",
        ]),
        opt(login()),
        any::<bool>(),
        ts(),
    )
        .prop_map(|(kind, actor_login, actor_is_bot, occurred_at)| Event {
            kind,
            actor_login,
            actor_is_bot,
            occurred_at,
        })
}

fn me() -> impl Strategy<Value = Me> {
    (
        prop::collection::vec(team(), 0..3),
        prop::collection::vec(
            pick(&["dependabot[bot]", " Renovate[bot]\t", "", "  ", "alice"]),
            0..3,
        ),
        0u32..10,
    )
        .prop_map(|(teams, muted_bots, stale_days)| Me {
            login: ME.into(),
            teams,
            muted_bots,
            stale_days,
        })
}

fn is_me(login: Option<&str>) -> bool {
    login.is_some_and(|l| l.eq_ignore_ascii_case(ME))
}

/// Removes every fact that would make me the author or a reviewer.
fn uninvolve(
    me: &Me,
    mut pr: Pr,
    participants: Vec<Participant>,
    reviews: Vec<Review>,
) -> (Pr, Vec<Participant>, Vec<Review>) {
    if is_me(pr.author_login.as_deref()) {
        pr.author_login = Some("someone-else".into());
    }
    let mine = |p: &Participant| {
        if p.is_team {
            me.teams.iter().any(|t| t.eq_ignore_ascii_case(&p.login))
        } else {
            is_me(Some(&p.login))
        }
    };
    let participants = participants
        .into_iter()
        .filter(|p| {
            let role = p.role.to_ascii_uppercase();
            match role.as_str() {
                "AUTHOR" | "REVIEWER" => p.is_team || !mine(p),
                "REVIEW_REQUESTED" | "MENTIONED" => !mine(p),
                _ => true,
            }
        })
        .collect();
    let reviews = reviews
        .into_iter()
        .map(|mut r| {
            if is_me(r.author_login.as_deref()) && !r.state.eq_ignore_ascii_case("PENDING") {
                r.submitted_at = None;
            }
            r
        })
        .collect();
    (pr, participants, reviews)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    #[test]
    fn uninvolved_pr_is_never_needs_me(
        me in me(),
        pr in pr(),
        participants in prop::collection::vec(participant(), 0..6),
        reviews in prop::collection::vec(review(), 0..5),
        threads in prop::collection::vec(thread(), 0..4),
        checks in prop::collection::vec(check(), 0..4),
        events in prop::collection::vec(event(), 0..6),
        now in ts(),
    ) {
        let (pr, participants, reviews) = uninvolve(&me, pr, participants, reviews);
        let d = derive(&pr, &participants, &reviews, &threads, &checks, &events, &me, &now);

        prop_assert_eq!(d.my_role, Role::None);
        prop_assert_eq!(d.bucket, Bucket::Waiting);
        prop_assert!(d.reason >= Reason::Draft, "reason {:?} is a NEEDS_ME code", d.reason);
        prop_assert!(
            d.reasons.iter().all(|r| r.bucket() == Bucket::Waiting),
            "reasons {:?} include a NEEDS_ME code",
            d.reasons
        );
        prop_assert_eq!(d.urgency, 0);
    }
}
