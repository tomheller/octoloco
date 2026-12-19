//! The time-boxed review session planner (U46-U48): given a time budget and
//! the PRs waiting on you, pick the ones that fit and say why. Pure: no I/O,
//! no clock, no globals; the same inputs always give the same plan.
//!
//! * **Cost** is an estimate of the minutes a PR takes, from its reason and
//!   its effective size (generated files count a tenth).
//! * **Value** is the PR's urgency (its reason's rank) plus how long it has
//!   waited, whether you were asked directly, re-reviews, pins, staleness and
//!   CI state.
//! * **Selection** is a 0/1 knapsack over half-minute units: maximise value
//!   within 85% of the budget, each PR costing its estimate plus one minute
//!   of switching overhead. The highest-value PR is always included when it
//!   fits the full budget; one that cannot fit is reported, never dropped
//!   silently.
//! * Your own PRs that need fixing, drafts and anything not in Needs me are
//!   never offered (U48).

use serde::{Deserialize, Serialize};
use specta::Type;

/// Share of the budget the plan fills; the rest absorbs overruns.
pub const PLAN_SHARE: f64 = 0.85;
/// Minutes added to each PR for switching to it.
pub const OVERHEAD_MIN: f64 = 1.0;
/// Longest budget the planner accepts, in minutes.
pub const MAX_BUDGET_MIN: u32 = 480;
/// Lines assumed when a PR has no stored size.
pub const DEFAULT_LINES: f64 = 150.0;
/// Planning resolution: costs and capacity are whole half-minutes.
const UNIT: f64 = 2.0;

/// What you are asked to do on a PR, from its primary reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Task {
    /// A first review (REVIEW_REQUESTED).
    Fresh,
    /// Look again after pushes or a re-request.
    Again,
    /// Answer replies in your threads.
    Replies,
    /// Approved and green: merge it.
    Merge,
}

fn task_of(reason: &str) -> Option<Task> {
    match reason {
        "REVIEW_REQUESTED" => Some(Task::Fresh),
        "RE_REVIEW_REQUESTED" | "NEW_COMMITS_SINCE_MY_REVIEW" => Some(Task::Again),
        "NEW_REPLIES_IN_MY_THREADS" => Some(Task::Replies),
        "READY_TO_MERGE" => Some(Task::Merge),
        // CHANGES_REQUESTED, CI_FAILING, MERGE_CONFLICT, UNRESOLVED_THREADS
        // (my own PRs that need fixing), and anything else, are not review.
        _ => None,
    }
}

/// The urgency of a reason, as `derive` ranks it: 100 minus ten a rank.
fn base_value(reason: &str) -> f64 {
    match reason {
        "REVIEW_REQUESTED" => 100.0,
        "RE_REVIEW_REQUESTED" => 90.0,
        "NEW_COMMITS_SINCE_MY_REVIEW" => 50.0,
        "NEW_REPLIES_IN_MY_THREADS" => 40.0,
        "READY_TO_MERGE" => 20.0,
        _ => 0.0,
    }
}

/// How the picked PRs are ordered in the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum SessionOrder {
    /// Highest value first.
    Value,
    /// Cheapest first, to build momentum.
    QuickWins,
}

/// One changed file, for the effective size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStat {
    pub path: String,
    pub additions: u32,
    pub deletions: u32,
}

/// A PR the planner may offer.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub pr_id: String,
    pub repo_full_name: String,
    pub number: u32,
    pub title: String,
    /// The primary reason code.
    pub reason: String,
    /// `NEEDS_ME` or `WAITING`.
    pub bucket: String,
    pub is_draft: bool,
    /// Your role: AUTHOR, REVIEWER, BOTH or NONE.
    pub my_role: String,
    /// Stored file list when complete; empty when none is stored.
    pub files: Vec<FileStat>,
    /// True when GitHub reports more files than are stored.
    pub files_truncated: bool,
    /// Whole-PR line totals, when stored.
    pub additions: Option<u32>,
    pub deletions: Option<u32>,
    /// Hours since the review was requested (or the PR last moved).
    pub waiting_hours: Option<f64>,
    /// You were asked by name, not only through a team.
    pub direct_request: bool,
    pub pinned: bool,
    pub is_stale: bool,
    /// SUCCESS, FAILURE, PENDING or ERROR.
    pub ci_state: Option<String>,
    /// You have opened this PR before.
    pub viewed_before: bool,
    pub author_is_bot: bool,
}

/// A PR in the plan.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct PlannedPr {
    pub pr_id: String,
    pub repo_full_name: String,
    pub number: u32,
    pub title: String,
    pub reason: String,
    /// Estimated minutes of review at your pace, to the half minute.
    pub est_min: f64,
    /// The same estimate at average pace (speed 1.0): what session history
    /// records, so the speed factor does not compound.
    pub base_min: f64,
    /// Relative worth; only the order matters.
    pub value: u32,
    /// Plain-words reasons it was picked.
    pub why: Vec<String>,
}

/// Why a PR was not picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
pub enum LeftOutCause {
    /// Alone it would take longer than the whole budget.
    TooBig,
    /// It fits the budget but not alongside the better picks.
    NoRoom,
}

/// A PR that qualified but is not in the plan.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct LeftOut {
    pub pr_id: String,
    pub repo_full_name: String,
    pub number: u32,
    pub title: String,
    pub reason: String,
    pub est_min: f64,
    /// The same estimate at average pace, as in [`PlannedPr`].
    pub base_min: f64,
    pub value: u32,
    pub cause: LeftOutCause,
}

/// The planner's answer.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct SessionPlan {
    pub budget_min: u32,
    /// Your speed factor the estimates were scaled by (1.0 = average).
    pub speed: f64,
    /// Estimated minutes of the picks, switching overhead included.
    pub planned_min: f64,
    pub items: Vec<PlannedPr>,
    /// Qualifying PRs that are not in the plan, best value first.
    pub left_out: Vec<LeftOut>,
}

/// A candidate with its numbers worked out.
struct Scored<'a> {
    c: &'a Candidate,
    est: f64,
    /// `est` at average pace.
    base: f64,
    value: f64,
    /// Whole half-minutes of `est + OVERHEAD_MIN`.
    cost: usize,
    why: Vec<String>,
}

/// Paths whose lines are machine output: a lockfile, snapshot, bundle or
/// generated code. Reading them costs little.
pub fn is_generated(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    const LOCKS: [&str; 10] = [
        "package-lock.json",
        "pnpm-lock.yaml",
        "yarn.lock",
        "cargo.lock",
        "go.sum",
        "poetry.lock",
        "gemfile.lock",
        "composer.lock",
        "bun.lockb",
        "flake.lock",
    ];
    LOCKS.contains(&name)
        || name.ends_with(".snap")
        || name.ends_with(".min.js")
        || name.ends_with(".min.css")
        || name.ends_with(".pb.go")
        || name.ends_with("_pb2.py")
        || name.contains(".generated.")
        || lower.starts_with("dist/")
        || lower.starts_with("vendor/")
        || lower.contains("/dist/")
        || lower.contains("/vendor/")
        || lower.contains("/__generated__/")
}

/// Lines to read: generated files count a tenth. Uses the stored file list
/// when it is complete, else the PR totals, else [`DEFAULT_LINES`].
pub fn effective_lines(c: &Candidate) -> f64 {
    if !c.files.is_empty() && !c.files_truncated {
        return c
            .files
            .iter()
            .map(|f| {
                let n = f64::from(f.additions) + f64::from(f.deletions);
                if is_generated(&f.path) { n * 0.1 } else { n }
            })
            .sum();
    }
    match (c.additions, c.deletions) {
        (Some(a), Some(d)) => f64::from(a) + f64::from(d),
        _ => DEFAULT_LINES,
    }
}

/// Estimated minutes for `c`, or `None` when the PR is not review work.
/// `speed` is your personal factor (1.0 = average), clamped to 0.5 to 2.
pub fn estimate_minutes(c: &Candidate, speed: f64) -> Option<f64> {
    let task = task_of(&c.reason)?;
    let fresh = (3.0 + effective_lines(c) / 40.0).min(60.0);
    let mut m = match task {
        Task::Fresh => fresh,
        Task::Again => (fresh * 0.4).max(2.0),
        Task::Replies => 3.0,
        Task::Merge => 2.0,
    };
    if c.viewed_before && matches!(task, Task::Fresh | Task::Again) {
        m *= 0.7;
    }
    if c.author_is_bot {
        m *= 0.5;
    }
    m *= clamp_speed(speed);
    Some(m.max(1.0))
}

fn clamp_speed(speed: f64) -> f64 {
    if speed.is_finite() {
        speed.clamp(0.5, 2.0)
    } else {
        1.0
    }
}

/// True when `reason` asks you to review (or merge), as opposed to your own
/// PR needing fixes; only these have a review estimate.
pub fn is_review_work(reason: &str) -> bool {
    task_of(reason).is_some()
}

/// Whether the planner may offer `c` at all (U48).
pub fn eligible(c: &Candidate) -> bool {
    c.bucket == "NEEDS_ME" && !c.is_draft && task_of(&c.reason).is_some()
}

fn value_of(c: &Candidate) -> (f64, Vec<String>) {
    let mut v = base_value(&c.reason);
    let mut why = Vec::new();
    if let Some(h) = c.waiting_hours.filter(|h| h.is_finite() && *h > 0.0) {
        let w = (5.0 * (1.0 + h / 6.0).log2()).min(20.0);
        v += w;
        if h >= 24.0 {
            let days = (h / 24.0).floor() as u32;
            why.push(format!(
                "waiting {days} {}",
                if days == 1 { "day" } else { "days" }
            ));
        }
    }
    if c.direct_request {
        v += 10.0;
        why.push("you were asked by name".into());
    }
    if matches!(
        c.reason.as_str(),
        "RE_REVIEW_REQUESTED" | "NEW_COMMITS_SINCE_MY_REVIEW"
    ) {
        v += 8.0;
        why.push("the author is waiting on a re-review".into());
    }
    if c.pinned {
        v += 5.0;
        why.push("pinned".into());
    }
    if c.is_stale {
        v += 5.0;
        why.push("stale".into());
    }
    if matches!(c.ci_state.as_deref(), Some("FAILURE" | "ERROR" | "PENDING")) {
        v -= 10.0;
        why.push("CI is not green yet".into());
    }
    (v.max(1.0), why)
}

fn half_minutes(minutes: f64) -> usize {
    (minutes * UNIT).ceil().max(0.0) as usize
}

/// `minutes` to the nearest half minute.
pub fn round_half(minutes: f64) -> f64 {
    (minutes * UNIT).round() / UNIT
}

fn score<'a>(c: &'a Candidate, speed: f64) -> Option<Scored<'a>> {
    if !eligible(c) {
        return None;
    }
    let est = estimate_minutes(c, speed)?;
    let (value, mut why) = value_of(c);
    why.insert(
        0,
        format!(
            "about {} min for ~{} lines",
            round_half(est),
            effective_lines(c).round() as u64
        ),
    );
    let base = estimate_minutes(c, 1.0)?;
    Some(Scored {
        c,
        est,
        base,
        value,
        cost: half_minutes(est + OVERHEAD_MIN),
        why,
    })
}

/// 0/1 knapsack: indices of `items` maximising total value within
/// `capacity` half-minutes. `items` must already be in a fixed order; ties
/// keep the earlier item, so the result is deterministic.
fn knapsack(items: &[&Scored<'_>], capacity: usize) -> Vec<usize> {
    let n = items.len();
    let w = capacity + 1;
    let mut best = vec![0i64; w];
    let mut take = vec![false; n * w];
    for (i, it) in items.iter().enumerate() {
        let val = (it.value * 10.0).round() as i64;
        for cap in (it.cost..w).rev() {
            let with = best[cap - it.cost] + val;
            if with > best[cap] {
                best[cap] = with;
                take[i * w + cap] = true;
            }
        }
    }
    let mut chosen = Vec::new();
    let mut cap = capacity;
    for i in (0..n).rev() {
        if take[i * w + cap] {
            chosen.push(i);
            cap -= items[i].cost;
        }
    }
    chosen.reverse();
    chosen
}

fn planned(s: &Scored<'_>) -> PlannedPr {
    PlannedPr {
        pr_id: s.c.pr_id.clone(),
        repo_full_name: s.c.repo_full_name.clone(),
        number: s.c.number,
        title: s.c.title.clone(),
        reason: s.c.reason.clone(),
        est_min: round_half(s.est),
        base_min: round_half(s.base),
        value: s.value.round() as u32,
        why: s.why.clone(),
    }
}

fn left_out(s: &Scored<'_>, cause: LeftOutCause) -> LeftOut {
    LeftOut {
        pr_id: s.c.pr_id.clone(),
        repo_full_name: s.c.repo_full_name.clone(),
        number: s.c.number,
        title: s.c.title.clone(),
        reason: s.c.reason.clone(),
        est_min: round_half(s.est),
        base_min: round_half(s.base),
        value: s.value.round() as u32,
        cause,
    }
}

/// Plans a session of `budget_min` minutes over `candidates`.
pub fn plan(
    candidates: &[Candidate],
    budget_min: u32,
    order: SessionOrder,
    speed: f64,
) -> SessionPlan {
    let budget_min = budget_min.min(MAX_BUDGET_MIN);
    let mut scored: Vec<Scored<'_>> = candidates.iter().filter_map(|c| score(c, speed)).collect();
    // A fixed order: best value first, then cheaper, then by id.
    scored.sort_by(|a, b| {
        b.value
            .total_cmp(&a.value)
            .then(a.cost.cmp(&b.cost))
            .then(a.c.pr_id.cmp(&b.c.pr_id))
    });
    let full = (f64::from(budget_min) * UNIT) as usize;
    let capacity = (f64::from(budget_min) * PLAN_SHARE * UNIT).floor() as usize;

    // The top PR is always in when it fits the whole budget.
    let anchor = scored.first().filter(|s| s.cost <= full).map(|_| 0usize);
    let mut room = capacity;
    if let Some(a) = anchor {
        room = capacity.saturating_sub(scored[a].cost);
    }
    let rest: Vec<&Scored<'_>> = scored
        .iter()
        .enumerate()
        .filter(|(i, s)| Some(*i) != anchor && s.cost <= room)
        .map(|(_, s)| s)
        .collect();
    let picked = knapsack(&rest, room);

    let mut chosen: Vec<&Scored<'_>> = Vec::new();
    if let Some(a) = anchor {
        chosen.push(&scored[a]);
    }
    chosen.extend(picked.iter().map(|&i| rest[i]));
    let chosen_ids: Vec<&str> = chosen.iter().map(|s| s.c.pr_id.as_str()).collect();

    let mut left: Vec<LeftOut> = scored
        .iter()
        .filter(|s| !chosen_ids.contains(&s.c.pr_id.as_str()))
        .map(|s| {
            left_out(
                s,
                if s.cost > full {
                    LeftOutCause::TooBig
                } else {
                    LeftOutCause::NoRoom
                },
            )
        })
        .collect();
    left.sort_by(|a, b| b.value.cmp(&a.value).then(a.pr_id.cmp(&b.pr_id)));

    let planned_cost: usize = chosen.iter().map(|s| s.cost).sum();
    SessionPlan {
        budget_min,
        speed: clamp_speed(speed),
        planned_min: planned_cost as f64 / UNIT,
        items: ordered(chosen, order),
        left_out: left,
    }
}

/// Orders the picks and keeps a repo's PRs together: repos by their best
/// PR (or cheapest, for quick wins), PRs inside a repo the same way.
fn ordered(chosen: Vec<&Scored<'_>>, order: SessionOrder) -> Vec<PlannedPr> {
    let key = |s: &Scored<'_>| match order {
        SessionOrder::Value => -s.value,
        SessionOrder::QuickWins => s.est,
    };
    let mut repos: Vec<(&str, f64)> = Vec::new();
    for s in &chosen {
        let k = key(s);
        match repos.iter_mut().find(|(r, _)| *r == s.c.repo_full_name) {
            Some((_, best)) => *best = best.min(k),
            None => repos.push((s.c.repo_full_name.as_str(), k)),
        }
    }
    repos.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(b.0)));
    let mut out = Vec::new();
    for (repo, _) in repos {
        let mut group: Vec<&&Scored<'_>> = chosen
            .iter()
            .filter(|s| s.c.repo_full_name == repo)
            .collect();
        group.sort_by(|a, b| key(a).total_cmp(&key(b)).then(a.c.pr_id.cmp(&b.c.pr_id)));
        out.extend(group.into_iter().map(|s| planned(s)));
    }
    out
}

#[cfg(test)]
#[path = "session_plan_tests.rs"]
mod session_plan_tests;
