//! U46-U48: the session planner's estimates, values, exclusions and
//! selection.

use super::*;

fn cand(id: &str, reason: &str, lines: u32) -> Candidate {
    Candidate {
        pr_id: id.into(),
        repo_full_name: "acme/api".into(),
        number: 1,
        title: format!("PR {id}"),
        reason: reason.into(),
        bucket: "NEEDS_ME".into(),
        is_draft: false,
        my_role: "REVIEWER".into(),
        files: Vec::new(),
        files_truncated: false,
        additions: Some(lines),
        deletions: Some(0),
        waiting_hours: None,
        direct_request: false,
        pinned: false,
        is_stale: false,
        ci_state: Some("SUCCESS".into()),
        viewed_before: false,
        author_is_bot: false,
    }
}

fn est(c: &Candidate) -> f64 {
    estimate_minutes(c, 1.0).unwrap()
}

fn ids(p: &SessionPlan) -> Vec<&str> {
    p.items.iter().map(|i| i.pr_id.as_str()).collect()
}

fn file(path: &str, additions: u32, deletions: u32) -> FileStat {
    FileStat {
        path: path.into(),
        additions,
        deletions,
    }
}

// --- estimates ---

#[test]
fn a_fresh_review_costs_three_minutes_plus_a_fortieth_of_a_minute_a_line_up_to_an_hour() {
    assert_eq!(est(&cand("a", "REVIEW_REQUESTED", 40)), 4.0);
    assert_eq!(est(&cand("a", "REVIEW_REQUESTED", 400)), 13.0);
    assert_eq!(est(&cand("a", "REVIEW_REQUESTED", 1200)), 33.0);
    assert_eq!(est(&cand("a", "REVIEW_REQUESTED", 100_000)), 60.0);
}

#[test]
fn a_re_review_costs_four_tenths_of_a_fresh_one_but_never_under_two_minutes() {
    assert!((est(&cand("a", "RE_REVIEW_REQUESTED", 400)) - 5.2).abs() < 1e-9);
    assert!((est(&cand("a", "NEW_COMMITS_SINCE_MY_REVIEW", 400)) - 5.2).abs() < 1e-9);
    assert_eq!(est(&cand("a", "RE_REVIEW_REQUESTED", 0)), 2.0);
}

#[test]
fn replies_and_merging_are_flat() {
    assert_eq!(est(&cand("a", "NEW_REPLIES_IN_MY_THREADS", 5000)), 3.0);
    assert_eq!(est(&cand("a", "READY_TO_MERGE", 5000)), 2.0);
}

#[test]
fn familiar_prs_and_bots_are_quicker_and_your_speed_scales_the_estimate() {
    let mut c = cand("a", "REVIEW_REQUESTED", 400);
    c.viewed_before = true;
    assert!((est(&c) - 9.1).abs() < 1e-9);
    c.viewed_before = false;
    c.author_is_bot = true;
    assert_eq!(est(&c), 6.5);
    let c = cand("a", "REVIEW_REQUESTED", 400);
    assert_eq!(estimate_minutes(&c, 2.0), Some(26.0));
    assert_eq!(estimate_minutes(&c, 0.5), Some(6.5));
    // Out-of-range or nonsense speeds are clamped or ignored.
    assert_eq!(estimate_minutes(&c, 9.0), Some(26.0));
    assert_eq!(estimate_minutes(&c, 0.0), Some(6.5));
    assert_eq!(estimate_minutes(&c, f64::NAN), Some(13.0));
}

#[test]
fn an_estimate_is_never_under_a_minute() {
    let mut c = cand("a", "READY_TO_MERGE", 0);
    c.author_is_bot = true;
    assert_eq!(estimate_minutes(&c, 0.5), Some(1.0));
}

#[test]
fn generated_files_count_a_tenth_and_the_file_list_beats_the_totals() {
    let mut c = cand("a", "REVIEW_REQUESTED", 99_999);
    c.files = vec![file("pnpm-lock.yaml", 900, 100), file("src/a.rs", 30, 10)];
    assert_eq!(effective_lines(&c), 140.0);
    // A truncated list is not trusted: the whole-PR totals are used.
    c.files_truncated = true;
    c.additions = Some(300);
    c.deletions = Some(100);
    assert_eq!(effective_lines(&c), 400.0);
    // Nothing stored: a middling default.
    c.additions = None;
    assert_eq!(effective_lines(&c), DEFAULT_LINES);
}

#[test]
fn generated_paths_are_recognised() {
    for p in [
        "Cargo.lock",
        "web/package-lock.json",
        "a/__snapshots__/x.snap",
        "dist/app.js",
        "ui/dist/app.js",
        "vendor/x/y.go",
        "api/svc.pb.go",
        "src/gen.generated.ts",
        "static/app.min.js",
    ] {
        assert!(is_generated(p), "{p}");
    }
    for p in [
        "src/main.rs",
        "distance.rs",
        "docs/lockfile.md",
        "src/vendored.rs",
    ] {
        assert!(!is_generated(p), "{p}");
    }
}

// --- who is offered ---

#[test]
fn your_own_prs_that_need_fixing_are_never_offered() {
    for r in [
        "CHANGES_REQUESTED",
        "CI_FAILING",
        "MERGE_CONFLICT",
        "UNRESOLVED_THREADS",
    ] {
        let mut c = cand("a", r, 10);
        c.my_role = "AUTHOR".into();
        assert!(!eligible(&c), "{r}");
        assert!(
            plan(&[c], 60, SessionOrder::Value, 1.0).items.is_empty(),
            "{r}"
        );
    }
}

#[test]
fn drafts_waiting_prs_and_unknown_reasons_are_not_offered() {
    let mut d = cand("a", "REVIEW_REQUESTED", 10);
    d.is_draft = true;
    let mut w = cand("b", "REVIEW_REQUESTED", 10);
    w.bucket = "WAITING".into();
    let u = cand("c", "SOMETHING_NEW", 10);
    let p = plan(&[d, w, u], 60, SessionOrder::Value, 1.0);
    assert!(p.items.is_empty() && p.left_out.is_empty());
}

#[test]
fn ready_to_merge_and_review_work_are_offered() {
    for r in [
        "REVIEW_REQUESTED",
        "RE_REVIEW_REQUESTED",
        "NEW_COMMITS_SINCE_MY_REVIEW",
        "NEW_REPLIES_IN_MY_THREADS",
        "READY_TO_MERGE",
    ] {
        assert!(eligible(&cand("a", r, 10)), "{r}");
    }
}

// --- value ---

fn value(c: &Candidate) -> f64 {
    value_of(c).0
}

#[test]
fn value_follows_the_reasons_rank() {
    let order = [
        "REVIEW_REQUESTED",
        "RE_REVIEW_REQUESTED",
        "NEW_COMMITS_SINCE_MY_REVIEW",
        "NEW_REPLIES_IN_MY_THREADS",
        "READY_TO_MERGE",
    ];
    let v: Vec<f64> = order.iter().map(|r| value(&cand("a", r, 10))).collect();
    // The two re-review kinds get the +8 bonus; the order of the ranks holds.
    assert!(
        v[0] > v[1] && v[1] > v[2] && v[2] > v[3] && v[3] > v[4],
        "{v:?}"
    );
}

#[test]
fn value_grows_with_waiting_time_but_saturates() {
    let mut c = cand("a", "REVIEW_REQUESTED", 10);
    let base = value(&c);
    c.waiting_hours = Some(6.0);
    let six = value(&c);
    c.waiting_hours = Some(72.0);
    let three_days = value(&c);
    c.waiting_hours = Some(100_000.0);
    let forever = value(&c);
    assert!(base < six && six < three_days && three_days < forever);
    assert_eq!(forever, base + 20.0);
    c.waiting_hours = Some(-5.0);
    assert_eq!(value(&c), base);
}

#[test]
fn direct_requests_pins_and_staleness_add_and_unfinished_ci_subtracts() {
    let plain = cand("a", "REVIEW_REQUESTED", 10);
    let base = value(&plain);
    let mut c = plain.clone();
    c.direct_request = true;
    assert_eq!(value(&c), base + 10.0);
    let mut c = plain.clone();
    c.pinned = true;
    assert_eq!(value(&c), base + 5.0);
    let mut c = plain.clone();
    c.is_stale = true;
    assert_eq!(value(&c), base + 5.0);
    for ci in ["FAILURE", "ERROR", "PENDING"] {
        let mut c = plain.clone();
        c.ci_state = Some(ci.into());
        assert_eq!(value(&c), base - 10.0, "{ci}");
    }
}

#[test]
fn the_reasons_given_name_what_raised_the_value() {
    let mut c = cand("a", "RE_REVIEW_REQUESTED", 400);
    c.waiting_hours = Some(50.0);
    c.direct_request = true;
    c.pinned = true;
    c.ci_state = Some("FAILURE".into());
    let p = plan(&[c], 60, SessionOrder::Value, 1.0);
    let why = &p.items[0].why;
    assert!(why[0].starts_with("about "), "{why:?}");
    for want in [
        "waiting 2 days",
        "you were asked by name",
        "the author is waiting on a re-review",
        "pinned",
        "CI is not green yet",
    ] {
        assert!(why.iter().any(|w| w == want), "{want} in {why:?}");
    }
}

// --- selection ---

#[test]
fn it_fills_the_budget_with_the_most_valuable_prs_that_fit() {
    // 30 min budget, 85% = 25.5 usable.
    let big = cand("big", "REVIEW_REQUESTED", 900);
    let mid = cand("mid", "REVIEW_REQUESTED", 300);
    let re = cand("re", "RE_REVIEW_REQUESTED", 120);
    let s1 = cand("s1", "NEW_REPLIES_IN_MY_THREADS", 0);
    let s2 = cand("s2", "READY_TO_MERGE", 0);
    let p = plan(&[big, mid, re, s1, s2], 30, SessionOrder::Value, 1.0);
    let picked = ids(&p);
    assert!(
        picked.contains(&"mid") && picked.contains(&"re"),
        "{picked:?}"
    );
    assert!(!picked.contains(&"big"), "{picked:?}");
    assert!(
        p.planned_min <= 30.0 * PLAN_SHARE + 1e-9,
        "{}",
        p.planned_min
    );
    let big_left = p.left_out.iter().find(|l| l.pr_id == "big").unwrap();
    // 25.5 min of review plus overhead fits the whole 30, just not beside the rest.
    assert_eq!(big_left.cause, LeftOutCause::NoRoom);
    assert_eq!(big_left.est_min, 25.5);
}

#[test]
fn the_top_pr_is_kept_even_when_two_small_ones_would_add_more_value_together() {
    // top: value 100+..., 20 min. Two replies (3 min each) are cheap.
    let top = cand("top", "REVIEW_REQUESTED", 640);
    let r1 = cand("r1", "NEW_REPLIES_IN_MY_THREADS", 0);
    let r2 = cand("r2", "READY_TO_MERGE", 0);
    let p = plan(&[r1, r2, top], 22, SessionOrder::Value, 1.0);
    assert!(ids(&p).contains(&"top"), "{:?}", ids(&p));
}

#[test]
fn a_pr_longer_than_the_whole_budget_is_reported_with_its_estimate() {
    let huge = cand("huge", "REVIEW_REQUESTED", 4000);
    let small = cand("small", "NEW_REPLIES_IN_MY_THREADS", 0);
    let p = plan(&[huge, small], 15, SessionOrder::Value, 1.0);
    assert_eq!(ids(&p), ["small"]);
    assert_eq!(p.left_out.len(), 1);
    assert_eq!(p.left_out[0].pr_id, "huge");
    assert_eq!(p.left_out[0].cause, LeftOutCause::TooBig);
    assert_eq!(p.left_out[0].est_min, 60.0);
}

#[test]
fn every_qualifying_pr_is_either_planned_or_left_out() {
    let cs: Vec<Candidate> = (0..12)
        .map(|i| cand(&format!("p{i:02}"), "REVIEW_REQUESTED", 40 * (i + 1)))
        .collect();
    let p = plan(&cs, 45, SessionOrder::Value, 1.0);
    assert_eq!(p.items.len() + p.left_out.len(), cs.len());
    let mut all: Vec<&str> = ids(&p);
    all.extend(p.left_out.iter().map(|l| l.pr_id.as_str()));
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), cs.len());
}

#[test]
fn a_roomy_budget_takes_everything_and_a_zero_budget_takes_nothing() {
    let cs = [
        cand("a", "REVIEW_REQUESTED", 40),
        cand("b", "READY_TO_MERGE", 0),
    ];
    let p = plan(&cs, 120, SessionOrder::Value, 1.0);
    assert_eq!(p.items.len(), 2);
    assert!(p.left_out.is_empty());
    let z = plan(&cs, 0, SessionOrder::Value, 1.0);
    assert!(z.items.is_empty());
    assert_eq!(z.left_out.len(), 2);
    assert!(z.left_out.iter().all(|l| l.cause == LeftOutCause::TooBig));
    assert_eq!(z.planned_min, 0.0);
}

#[test]
fn nothing_to_review_is_an_empty_plan() {
    let p = plan(&[], 30, SessionOrder::Value, 1.0);
    assert!(p.items.is_empty() && p.left_out.is_empty());
    assert_eq!(p.budget_min, 30);
}

#[test]
fn the_budget_is_capped() {
    assert_eq!(
        plan(&[], 100_000, SessionOrder::Value, 1.0).budget_min,
        MAX_BUDGET_MIN
    );
}

#[test]
fn the_same_input_in_any_order_gives_the_same_plan() {
    let cs: Vec<Candidate> = (0..9)
        .map(|i| {
            let mut c = cand(
                &format!("p{i}"),
                if i % 3 == 0 {
                    "RE_REVIEW_REQUESTED"
                } else {
                    "REVIEW_REQUESTED"
                },
                60 * (i + 1),
            );
            c.repo_full_name = if i % 2 == 0 {
                "acme/api".into()
            } else {
                "acme/web".into()
            };
            c
        })
        .collect();
    let a = plan(&cs, 40, SessionOrder::Value, 1.0);
    let mut rev = cs.clone();
    rev.reverse();
    assert_eq!(a, plan(&rev, 40, SessionOrder::Value, 1.0));
}

// --- order ---

fn in_repo(id: &str, repo: &str, reason: &str, lines: u32) -> Candidate {
    let mut c = cand(id, reason, lines);
    c.repo_full_name = repo.into();
    c
}

#[test]
fn picks_are_ordered_by_value_with_a_repos_prs_kept_together() {
    let cs = [
        in_repo("a1", "acme/api", "REVIEW_REQUESTED", 40),
        in_repo("w1", "acme/web", "RE_REVIEW_REQUESTED", 40),
        in_repo("a2", "acme/api", "NEW_REPLIES_IN_MY_THREADS", 0),
        in_repo("w2", "acme/web", "READY_TO_MERGE", 0),
    ];
    let p = plan(&cs, 60, SessionOrder::Value, 1.0);
    assert_eq!(ids(&p), ["a1", "a2", "w1", "w2"]);
}

#[test]
fn quick_wins_puts_the_cheapest_first() {
    let cs = [
        in_repo("slow", "acme/api", "REVIEW_REQUESTED", 400),
        in_repo("fast", "acme/web", "READY_TO_MERGE", 0),
        in_repo("mid", "acme/web", "NEW_REPLIES_IN_MY_THREADS", 0),
    ];
    let p = plan(&cs, 60, SessionOrder::QuickWins, 1.0);
    assert_eq!(ids(&p), ["fast", "mid", "slow"]);
}

#[test]
fn estimates_are_rounded_to_the_half_minute_in_the_output() {
    let p = plan(
        &[cand("a", "RE_REVIEW_REQUESTED", 400)],
        60,
        SessionOrder::Value,
        1.0,
    );
    assert_eq!(p.items[0].est_min, 5.0);
}

#[test]
fn left_out_prs_carry_the_unscaled_estimate_too() {
    let p = plan(
        &[cand("huge", "REVIEW_REQUESTED", 400)],
        5,
        SessionOrder::Value,
        2.0,
    );
    assert_eq!(p.left_out[0].est_min, 26.0);
    assert_eq!(p.left_out[0].base_min, 13.0);
    assert_eq!(p.speed, 2.0);
}
