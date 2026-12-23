//! The pure inbox engine (I1, I2, I4-I8): `derive(pr, participants, reviews,
//! threads, checks, events, me, now) -> Derived`, per docs/sync-design.md
//! section 2. No I/O, no clock, no globals: the same inputs (in any order)
//! always give the same result.
//!
//! * Reviewer rules (in order): REVIEW_REQUESTED, RE_REVIEW_REQUESTED,
//!   NEW_COMMITS_SINCE_MY_REVIEW, NEW_REPLIES_IN_MY_THREADS, else
//!   AWAITING_AUTHOR.
//! * Author rules (in order): CHANGES_REQUESTED, CI_FAILING, MERGE_CONFLICT,
//!   UNRESOLVED_THREADS, READY_TO_MERGE, DRAFT, CI_PENDING, BEHIND_BASE (a
//!   quiet WAITING note: out of date with its base), else
//!   AWAITING_REVIEWERS.
//! * BOTH evaluates both sets; the primary reason is the highest-priority
//!   match ([`Reason`] is declared in priority order, every NEEDS_ME code
//!   before every WAITING code) and `reasons` holds every match in that
//!   order.
//! * Others' drafts are WAITING / DRAFT, never NEEDS_ME (decision 3).
//! * Team review requests (`org/slug` in [`Me::teams`]) count as requests to
//!   me (decision 2). Logins compare case-insensitively everywhere.
//! * Bot activity counts (decision 4) unless the actor is muted: entries are
//!   trimmed of space, tab, LF and CR, compared case-insensitively, a blank
//!   entry mutes nobody and a missing actor is never muted (the same
//!   semantics as `settings.rs` and migration 0006's `v_inbox`).
//! * A PR where I am neither author nor reviewer is never NEEDS_ME (I4).
//!
//! Interpretations of the design where it is terse:
//! * "I reviewed, then a re-request event for me": GitHub drops a reviewer
//!   from the requested list when they review and adds them back on a
//!   re-request, so a current request (to me or my team) after a submitted
//!   review of mine is a re-request.
//! * "A thread I started has a newer comment from someone else" and
//!   "unresolved threads with a reply from someone else" both mean: the
//!   newest counted comment by someone else is newer than my newest comment
//!   in that thread (an answered thread no longer needs me). Comments by
//!   muted bots are not counted.
//! * NEW_COMMITS_SINCE_MY_REVIEW does not fire when every push recorded
//!   after my review came from a muted bot.
//! * CI state is the PR's rollup (`ci_state`); when that is unknown it is
//!   computed from the check runs on the head commit.
//! * A PR where I am neither author nor reviewer (assignee or not listed) is
//!   WAITING: DRAFT if it is a draft, else AWAITING_REVIEWERS.
//! * MENTIONED (I16) needs me whatever my role, even on another person's
//!   draft: someone mentioned me or one of my teams and I have not replied
//!   since. The store supplies it as a MENTIONED participant.
//! * `stale_days == 0` disables the stale flag.

/// Every reason code, declared in global priority order (first = highest).
/// The derived `Ord` is the priority used for BOTH and for `reasons`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Reason {
    // NEEDS_ME
    ReviewRequested,
    ReReviewRequested,
    ChangesRequested,
    CiFailing,
    MergeConflict,
    NewCommitsSinceMyReview,
    NewRepliesInMyThreads,
    Mentioned,
    UnresolvedThreads,
    ReadyToMerge,
    // WAITING
    Draft,
    CiPending,
    BehindBase,
    AwaitingReviewers,
    AwaitingAuthor,
}

impl Reason {
    /// Every code, in priority order.
    pub const ALL: [Reason; 15] = [
        Reason::ReviewRequested,
        Reason::ReReviewRequested,
        Reason::ChangesRequested,
        Reason::CiFailing,
        Reason::MergeConflict,
        Reason::NewCommitsSinceMyReview,
        Reason::NewRepliesInMyThreads,
        Reason::Mentioned,
        Reason::UnresolvedThreads,
        Reason::ReadyToMerge,
        Reason::Draft,
        Reason::CiPending,
        Reason::BehindBase,
        Reason::AwaitingReviewers,
        Reason::AwaitingAuthor,
    ];

    /// The code stored in `pr_derived.reason` / `reasons_json`.
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::ReviewRequested => "REVIEW_REQUESTED",
            Reason::ReReviewRequested => "RE_REVIEW_REQUESTED",
            Reason::ChangesRequested => "CHANGES_REQUESTED",
            Reason::CiFailing => "CI_FAILING",
            Reason::MergeConflict => "MERGE_CONFLICT",
            Reason::NewCommitsSinceMyReview => "NEW_COMMITS_SINCE_MY_REVIEW",
            Reason::NewRepliesInMyThreads => "NEW_REPLIES_IN_MY_THREADS",
            Reason::UnresolvedThreads => "UNRESOLVED_THREADS",
            Reason::ReadyToMerge => "READY_TO_MERGE",
            Reason::Draft => "DRAFT",
            Reason::CiPending => "CI_PENDING",
            Reason::BehindBase => "BEHIND_BASE",
            Reason::AwaitingReviewers => "AWAITING_REVIEWERS",
            Reason::AwaitingAuthor => "AWAITING_AUTHOR",
            Reason::Mentioned => "MENTIONED",
        }
    }

    /// The bucket a reason puts a PR in.
    pub fn bucket(self) -> Bucket {
        if self < Reason::Draft {
            Bucket::NeedsMe
        } else {
            Bucket::Waiting
        }
    }
}

/// `pr_derived.bucket`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bucket {
    NeedsMe,
    Waiting,
}

impl Bucket {
    pub fn as_str(self) -> &'static str {
        match self {
            Bucket::NeedsMe => "NEEDS_ME",
            Bucket::Waiting => "WAITING",
        }
    }
}

/// `pr_derived.my_role`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Author,
    Reviewer,
    Both,
    None,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Author => "AUTHOR",
            Role::Reviewer => "REVIEWER",
            Role::Both => "BOTH",
            Role::None => "NONE",
        }
    }
}

/// The list-level PR fields derive reads.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Pr {
    pub author_login: Option<String>,
    /// `OPEN`, `CLOSED` or `MERGED`.
    pub state: String,
    pub is_draft: bool,
    pub head_sha: Option<String>,
    pub review_decision: Option<String>,
    pub mergeable: Option<String>,
    pub merge_state_status: Option<String>,
    pub ci_state: Option<String>,
    pub created_at: String,
    pub remote_updated_at: String,
}

/// One `pr_participant` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Participant {
    /// A user login, or `org/slug` for a team.
    pub login: String,
    /// `AUTHOR`, `ASSIGNEE`, `REVIEW_REQUESTED`, `REVIEWER` or `MENTIONED`.
    pub role: String,
    pub is_team: bool,
}

/// One review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Review {
    pub author_login: Option<String>,
    /// `APPROVED`, `CHANGES_REQUESTED`, `COMMENTED`, `DISMISSED`, `PENDING`.
    pub state: String,
    pub commit_sha: Option<String>,
    pub submitted_at: Option<String>,
}

/// One comment in a review thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadComment {
    pub author_login: Option<String>,
    pub created_at: String,
}

/// One review thread with its comments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thread {
    pub root_author_login: Option<String>,
    pub is_resolved: bool,
    pub comments: Vec<ThreadComment>,
}

/// One check run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub head_sha: String,
    pub status: Option<String>,
    pub conclusion: Option<String>,
}

/// One `pr_event` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub kind: String,
    pub actor_login: Option<String>,
    pub actor_is_bot: bool,
    pub occurred_at: String,
}

/// The viewer and the settings derive depends on.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Me {
    pub login: String,
    /// My teams as `org/slug` (from `my_team`).
    pub teams: Vec<String>,
    /// The `muted_bots` setting, as stored.
    pub muted_bots: Vec<String>,
    /// The `stale_days` setting.
    pub stale_days: u32,
}

/// What derive computes for one PR (`pr_derived` minus `computed_at`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Derived {
    pub my_role: Role,
    pub bucket: Bucket,
    /// The primary reason: `reasons[0]`.
    pub reason: Reason,
    /// Every matching reason, in priority order, without duplicates.
    pub reasons: Vec<Reason>,
    /// Higher is more urgent; 0 for WAITING.
    pub urgency: i64,
    pub is_stale: bool,
}

impl Derived {
    /// `reasons` as the JSON array stored in `reasons_json`.
    pub fn reasons_json(&self) -> String {
        let codes: Vec<String> = self
            .reasons
            .iter()
            .map(|r| format!("\"{}\"", r.as_str()))
            .collect();
        format!("[{}]", codes.join(","))
    }
}

/// The characters trimmed from a muted bot entry (as `settings::BOT_TRIM`
/// and migration 0006).
const BOT_TRIM: [char; 4] = [' ', '\t', '\n', '\r'];

fn same_login(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

fn upper(s: &Option<String>) -> String {
    s.as_deref().unwrap_or("").to_ascii_uppercase()
}

/// Whether the muted-bots entry `entry` names `login`: the same name in any
/// case, or a bot's name without its `[bot]`.
pub fn mutes(entry: &str, login: &str) -> bool {
    let bare = login.len().checked_sub("[bot]".len()).and_then(|n| {
        let (name, suffix) = (login.get(..n)?, login.get(n..)?);
        suffix.eq_ignore_ascii_case("[bot]").then_some(name)
    });
    same_login(entry, login) || bare.is_some_and(|name| same_login(entry, name))
}

/// Precomputed viewer facts.
struct Ctx<'a> {
    me: &'a Me,
}

impl Ctx<'_> {
    fn is_me(&self, login: Option<&str>) -> bool {
        login.is_some_and(|l| same_login(l, &self.me.login))
    }

    fn is_my_team(&self, login: &str) -> bool {
        self.me.teams.iter().any(|t| same_login(t, login))
    }

    /// A muted actor: a non-blank trimmed entry equal to the login (any case).
    /// A missing actor is never muted.
    fn is_muted(&self, login: Option<&str>) -> bool {
        let Some(login) = login else { return false };
        self.me.muted_bots.iter().any(|b| {
            let t = b.trim_matches(&BOT_TRIM[..]);
            !t.is_empty() && mutes(t, login)
        })
    }

    /// Activity by someone other than me that counts (not a muted bot).
    fn counts_as_other(&self, login: Option<&str>) -> bool {
        !self.is_me(login) && !self.is_muted(login)
    }

    /// The thread's newest counted comment by someone else is newer than my
    /// newest comment in it.
    fn awaits_my_reply(&self, t: &Thread) -> bool {
        let mine = t
            .comments
            .iter()
            .filter(|c| self.is_me(c.author_login.as_deref()))
            .map(|c| c.created_at.as_str())
            .max();
        let other = t
            .comments
            .iter()
            .filter(|c| self.counts_as_other(c.author_login.as_deref()))
            .map(|c| c.created_at.as_str())
            .max();
        match (other, mine) {
            (Some(o), Some(m)) => o > m,
            (Some(_), None) => true,
            _ => false,
        }
    }

    fn thread_root<'t>(&self, t: &'t Thread) -> Option<&'t str> {
        t.root_author_login.as_deref().or_else(|| {
            t.comments
                .iter()
                .min_by(|a, b| a.created_at.cmp(&b.created_at))
                .and_then(|c| c.author_login.as_deref())
        })
    }
}

/// The PR's CI state: the rollup when known, else computed from the check
/// runs on the head commit (`None` when nothing is known).
fn ci_state(pr: &Pr, checks: &[Check]) -> Option<String> {
    if let Some(s) = pr.ci_state.as_deref().filter(|s| !s.trim().is_empty()) {
        return Some(s.to_ascii_uppercase());
    }
    let head = pr.head_sha.as_deref()?;
    let on_head: Vec<&Check> = checks
        .iter()
        .filter(|c| same_login(&c.head_sha, head))
        .collect();
    if on_head.is_empty() {
        return None;
    }
    let failed = on_head.iter().any(|c| {
        matches!(
            upper(&c.conclusion).as_str(),
            "FAILURE" | "TIMED_OUT" | "CANCELLED" | "STARTUP_FAILURE" | "ACTION_REQUIRED"
        )
    });
    if failed {
        return Some("FAILURE".into());
    }
    if on_head.iter().any(|c| upper(&c.status) != "COMPLETED") {
        return Some("PENDING".into());
    }
    Some("SUCCESS".into())
}

/// My latest submitted (non-pending) review: (submitted_at, commit_sha).
/// Ties on time pick the greatest sha, so input order never matters.
fn my_last_review<'a>(ctx: &Ctx, reviews: &'a [Review]) -> Option<(&'a str, Option<&'a str>)> {
    reviews
        .iter()
        .filter(|r| ctx.is_me(r.author_login.as_deref()))
        .filter(|r| !r.state.eq_ignore_ascii_case("PENDING"))
        .filter_map(|r| {
            r.submitted_at
                .as_deref()
                .map(|t| (t, r.commit_sha.as_deref()))
        })
        .max()
}

fn reviewer_reasons(
    ctx: &Ctx,
    pr: &Pr,
    requested: bool,
    threads: &[Thread],
    reviews: &[Review],
    events: &[Event],
) -> Vec<Reason> {
    let mut out = Vec::new();
    let last = my_last_review(ctx, reviews);
    // 1-2: requested of me (or my team), before or after a review of mine.
    if requested {
        out.push(if last.is_some() {
            Reason::ReReviewRequested
        } else {
            Reason::ReviewRequested
        });
    }
    // 3: my last review is not of the head commit, and the PR isn't draft.
    if let (Some((at, Some(sha))), Some(head)) = (last, pr.head_sha.as_deref())
        && !pr.is_draft
        && !same_login(sha, head)
    {
        let pushes: Vec<&Event> = events
            .iter()
            .filter(|e| matches!(e.kind.as_str(), "COMMIT_PUSHED" | "FORCE_PUSHED"))
            .filter(|e| e.occurred_at.as_str() > at)
            .collect();
        let only_muted = !pushes.is_empty()
            && pushes
                .iter()
                .all(|e| ctx.is_muted(e.actor_login.as_deref()));
        if !only_muted {
            out.push(Reason::NewCommitsSinceMyReview);
        }
    }
    // 4: a thread I started has a newer comment from someone else.
    if threads
        .iter()
        .any(|t| ctx.is_me(ctx.thread_root(t)) && ctx.awaits_my_reply(t))
    {
        out.push(Reason::NewRepliesInMyThreads);
    }
    // 5: otherwise.
    if out.is_empty() {
        out.push(Reason::AwaitingAuthor);
    }
    out
}

fn author_reasons(ctx: &Ctx, pr: &Pr, ci: Option<&str>, threads: &[Thread]) -> Vec<Reason> {
    let mut out = Vec::new();
    if upper(&pr.review_decision) == "CHANGES_REQUESTED" {
        out.push(Reason::ChangesRequested);
    }
    if matches!(ci, Some("FAILURE" | "ERROR")) {
        out.push(Reason::CiFailing);
    }
    if upper(&pr.mergeable) == "CONFLICTING" {
        out.push(Reason::MergeConflict);
    }
    if threads
        .iter()
        .any(|t| !t.is_resolved && ctx.awaits_my_reply(t))
    {
        out.push(Reason::UnresolvedThreads);
    }
    if upper(&pr.review_decision) == "APPROVED"
        && ci == Some("SUCCESS")
        && upper(&pr.merge_state_status) == "CLEAN"
    {
        out.push(Reason::ReadyToMerge);
    }
    if pr.is_draft {
        out.push(Reason::Draft);
    }
    if ci == Some("PENDING") {
        out.push(Reason::CiPending);
    }
    // Out of date with its base but otherwise fine: a quiet note, not a call to act.
    if upper(&pr.merge_state_status) == "BEHIND" && upper(&pr.mergeable) != "CONFLICTING" {
        out.push(Reason::BehindBase);
    }
    if out.is_empty() {
        out.push(Reason::AwaitingReviewers);
    }
    out
}

/// Seconds since the epoch for `YYYY-MM-DDTHH:MM:SS` followed by an
/// optional fraction and `Z`; `None` for anything else.
pub fn parse_ts(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' {
        return None;
    }
    if b[16] != b':' || *b.last()? != b'Z' {
        return None;
    }
    let tail = &s[19..s.len() - 1];
    if !(tail.is_empty()
        || (tail.starts_with('.')
            && tail.len() > 1
            && tail[1..].bytes().all(|c| c.is_ascii_digit())))
    {
        return None;
    }
    let num = |r: std::ops::Range<usize>| -> Option<i64> {
        let part = s.get(r)?;
        if !part.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        part.parse().ok()
    };
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (hh, mm, ss) = (num(11..13)?, num(14..16)?, num(17..19)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || hh > 23 || mm > 59 || ss > 60 {
        return None;
    }
    // Days from civil (Howard Hinnant).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hh * 3600 + mm * 60 + ss)
}

/// Open, and no counted activity for `stale_days`. Activity is the PR's
/// creation, reviews, thread comments and events, leaving out muted bots;
/// with no detail stored at all, GitHub's `updatedAt` stands in.
fn is_stale(
    ctx: &Ctx,
    pr: &Pr,
    reviews: &[Review],
    threads: &[Thread],
    events: &[Event],
    now: &str,
) -> bool {
    if !pr.state.eq_ignore_ascii_case("OPEN") || ctx.me.stale_days == 0 {
        return false;
    }
    let mut times: Vec<&str> = vec![pr.created_at.as_str()];
    let no_detail = reviews.is_empty() && threads.is_empty() && events.is_empty();
    if no_detail {
        times.push(pr.remote_updated_at.as_str());
    }
    times.extend(
        reviews
            .iter()
            .filter(|r| !ctx.is_muted(r.author_login.as_deref()))
            .filter_map(|r| r.submitted_at.as_deref()),
    );
    times.extend(threads.iter().flat_map(|t| {
        t.comments
            .iter()
            .filter(|c| !ctx.is_muted(c.author_login.as_deref()))
            .map(|c| c.created_at.as_str())
    }));
    times.extend(
        events
            .iter()
            .filter(|e| !ctx.is_muted(e.actor_login.as_deref()))
            .map(|e| e.occurred_at.as_str()),
    );
    let Some(last) = times.iter().filter_map(|t| parse_ts(t)).max() else {
        return false;
    };
    let Some(now) = parse_ts(now) else {
        return false;
    };
    now - last >= i64::from(ctx.me.stale_days) * 86_400
}

/// Classifies one PR (see the module docs). Pure and deterministic.
#[allow(clippy::too_many_arguments)] // the signature is fixed by docs/sync-design.md section 2
pub fn derive(
    pr: &Pr,
    participants: &[Participant],
    reviews: &[Review],
    threads: &[Thread],
    checks: &[Check],
    events: &[Event],
    me: &Me,
    now: &str,
) -> Derived {
    let ctx = Ctx { me };
    let has = |role: &str, team_ok: bool| {
        participants.iter().any(|p| {
            p.role.eq_ignore_ascii_case(role)
                && if p.is_team {
                    team_ok && ctx.is_my_team(&p.login)
                } else {
                    ctx.is_me(Some(&p.login))
                }
        })
    };
    let author = ctx.is_me(pr.author_login.as_deref()) || has("AUTHOR", false);
    let requested = has("REVIEW_REQUESTED", true);
    let reviewed = my_last_review(&ctx, reviews).is_some();
    let reviewer = requested || reviewed || has("REVIEWER", false);
    let my_role = match (author, reviewer) {
        (true, true) => Role::Both,
        (true, false) => Role::Author,
        (false, true) => Role::Reviewer,
        (false, false) => Role::None,
    };

    let ci = ci_state(pr, checks);
    // A mention (of me or of a team of mine) that I have not answered is a
    // direct ask: it needs me, even on another person's draft.
    let mentioned = has("MENTIONED", true);
    let mut reasons: Vec<Reason> = if pr.is_draft && !author {
        // Others' drafts: shown, but WAITING / DRAFT (decision 3).
        vec![Reason::Draft]
    } else {
        let mut r = Vec::new();
        if reviewer {
            r.extend(reviewer_reasons(
                &ctx, pr, requested, threads, reviews, events,
            ));
        }
        if author {
            r.extend(author_reasons(&ctx, pr, ci.as_deref(), threads));
        }
        if r.is_empty() && !mentioned {
            r.push(Reason::AwaitingReviewers);
        }
        r
    };
    if mentioned {
        reasons.push(Reason::Mentioned);
    }
    reasons.sort();
    reasons.dedup();
    let reason = reasons
        .first()
        .copied()
        .unwrap_or(Reason::AwaitingReviewers);
    let bucket = reason.bucket();
    let urgency = match bucket {
        // Rank 0 (REVIEW_REQUESTED) is 100; each lower priority 10 less.
        Bucket::NeedsMe => 100 - 10 * (reason as i64),
        Bucket::Waiting => 0,
    };
    Derived {
        my_role,
        bucket,
        reason,
        reasons,
        urgency,
        is_stale: is_stale(&ctx, pr, reviews, threads, events, now),
    }
}
