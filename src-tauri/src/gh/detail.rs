//! Detail fetch (S11): one GraphQL query fetches a bounded batch of PRs by
//! node id, one alias (`p0`, `p1`, ...) per PR. The query text depends only
//! on the batch size; every node id travels as a `$idN: ID!` variable and is
//! checked against a pinned alphabet before anything reaches `gh`.

use super::{client::GhClient, error::GhError};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;

/// Most PRs fetched by one query. Per PR the query asks for at most
/// 50 reviews, 100 threads x 100 comments, 100 comments, 100 checks, 100
/// changed files and 100 timeline items, so a batch stays far below GitHub's node limit.
pub const MAX_BATCH: usize = 10;

/// Most changed files fetched per PR: one page, GitHub's page maximum.
/// A PR with more files reports its `files_total`, never a second page.
pub const MAX_FILES: usize = 100;

/// Upper bound on node id length; real ids are a few dozen bytes.
pub const NODE_ID_MAX_LEN: usize = 128;

/// The pinned node id alphabet: ASCII letters, digits, `_`, `-` (new
/// `PR_kwDO...` ids, base64url) and `+`, `/` (legacy base64 ids), with at
/// most two `=` and only as trailing padding. The first byte must be a
/// letter, so a value is never a flag, a sign, a number, or an `@file`.
pub fn node_id_ok(id: &str) -> bool {
    let b = id.as_bytes();
    let body = b.iter().rposition(|&x| x != b'=').map_or(0, |i| i + 1);
    (1..=NODE_ID_MAX_LEN).contains(&b.len())
        && body > 0
        && b.len() - body <= 2
        && b[0].is_ascii_alphabetic()
        && b[..body]
            .iter()
            .all(|&c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'+' | b'/'))
        // gh `-F` would type these spellings instead of sending a string.
        && !matches!(id, "true" | "false" | "null")
}

/// The fields fetched for every PR. Read-only selection set; no node id
/// or other caller value ever appears in it.
pub const DETAIL_FRAGMENT: &str = "fragment PrDetail on PullRequest { \
id number updatedAt headRefOid isCrossRepository body \
reviews(last: 50) { nodes { id state submittedAt body \
author { __typename login } commit { oid } } } \
reviewThreads(last: 100) { totalCount nodes { id path line startLine diffSide startDiffSide isResolved isOutdated \
comments(first: 100) { nodes { id bodyText url createdAt author { __typename login } } } } } \
comments(last: 100) { totalCount nodes { id body bodyText url createdAt author { __typename login } } } \
files(first: 100) { totalCount nodes { path additions deletions changeType } } \
commits(last: 1) { nodes { commit { oid statusCheckRollup { \
contexts(first: 100) { nodes { __typename \
... on CheckRun { id name status conclusion detailsUrl completedAt } } } } } } } \
timelineItems(last: 100, itemTypes: [PULL_REQUEST_COMMIT, HEAD_REF_FORCE_PUSHED_EVENT, \
REVIEW_REQUESTED_EVENT, READY_FOR_REVIEW_EVENT, MERGED_EVENT, CLOSED_EVENT, REOPENED_EVENT]) { \
nodes { __typename \
... on PullRequestCommit { id commit { oid committedDate author { user { login } } } } \
... on HeadRefForcePushedEvent { id createdAt actor { __typename login } afterCommit { oid } } \
... on ReviewRequestedEvent { id createdAt actor { __typename login } } \
... on ReadyForReviewEvent { id createdAt actor { __typename login } } \
... on MergedEvent { id createdAt actor { __typename login } commit { oid } } \
... on ClosedEvent { id createdAt actor { __typename login } } \
... on ReopenedEvent { id createdAt actor { __typename login } } } } }";

/// The response alias for the PR at `i` in the batch.
pub fn alias(i: usize) -> String {
    format!("p{i}")
}

/// The query for a batch of `n` PRs: `$id0..$id{n-1}` declared as `ID!`,
/// one `pN: node(id: $idN) { ...PrDetail }` alias each.
pub fn batch_query(n: usize) -> Result<String, GhError> {
    if !(1..=MAX_BATCH).contains(&n) {
        return Err(GhError::Forbidden(format!(
            "detail batch must hold 1..={MAX_BATCH} PRs"
        )));
    }
    let decls: Vec<String> = (0..n).map(|i| format!("$id{i}: ID!")).collect();
    let fields: Vec<String> = (0..n)
        .map(|i| format!("{}: node(id: $id{i}) {{ ...PrDetail }}", alias(i)))
        .collect();
    Ok(format!(
        "query({}) {{ {} }} {DETAIL_FRAGMENT}",
        decls.join(", "),
        fields.join(" ")
    ))
}

/// Query and variables for a batch. Refuses (with nothing built) an empty
/// or oversized batch, a duplicate, or any id outside the pinned alphabet.
pub fn batch_request(ids: &[&str]) -> Result<(String, Vec<(String, String)>), GhError> {
    let query = batch_query(ids.len())?;
    let mut seen = HashSet::new();
    let mut vars = Vec::with_capacity(ids.len());
    for (i, id) in ids.iter().enumerate() {
        if !node_id_ok(id) {
            return Err(GhError::Forbidden(
                "node id outside the pinned alphabet".into(),
            ));
        }
        if !seen.insert(*id) {
            return Err(GhError::Forbidden("duplicate node id in a batch".into()));
        }
        vars.push((format!("id{i}"), id.to_string()));
    }
    Ok((query, vars))
}

/// GraphQL names an app account without the `[bot]` the rest of GitHub shows
/// (`dependabot`); it is added so a bot has one name everywhere.
pub(crate) fn bot_login(login: String) -> String {
    if login.ends_with("[bot]") {
        login
    } else {
        format!("{login}[bot]")
    }
}

/// A user, bot or other actor; `is_bot` is true for GitHub `Bot` actors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    pub login: String,
    pub is_bot: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReviewState {
    Approved,
    ChangesRequested,
    Commented,
    Dismissed,
    Pending,
}

/// How a file changed in a PR, as GitHub's `PatchStatus` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ChangeType {
    Added,
    Deleted,
    Modified,
    Renamed,
    Copied,
    Changed,
}

impl ChangeType {
    /// The status word the `pr_file` table stores for this change.
    pub fn as_status(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Deleted => "removed",
            Self::Modified => "modified",
            Self::Renamed => "renamed",
            Self::Copied => "copied",
            Self::Changed => "changed",
        }
    }
}

/// One changed file of a PR.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedFile {
    pub path: String,
    pub additions: u64,
    pub deletions: u64,
    pub change_type: ChangeType,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Review {
    pub id: String,
    /// `None` for a deleted account.
    pub author: Option<Actor>,
    pub state: ReviewState,
    /// The commit the review was made against.
    pub commit_sha: Option<String>,
    /// `None` while the review is pending.
    pub submitted_at: Option<String>,
    /// Its summary, as Markdown.
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub id: String,
    pub author: Option<Actor>,
    /// As plain text.
    pub body: String,
    /// As Markdown; only for general comments.
    pub markdown: Option<String>,
    pub url: String,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thread {
    pub id: String,
    pub path: String,
    /// `None` for an outdated thread whose line no longer exists.
    pub line: Option<i64>,
    /// The line is one of the old version.
    pub old_side: bool,
    /// The first line, for a thread on several.
    pub start_line: Option<i64>,
    pub start_old_side: bool,
    pub is_resolved: bool,
    pub is_outdated: bool,
    pub comments: Vec<Comment>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckRun {
    pub id: String,
    pub name: String,
    /// QUEUED | IN_PROGRESS | COMPLETED | ... as GitHub sends it.
    pub status: String,
    pub conclusion: Option<String>,
    pub details_url: Option<String>,
    pub completed_at: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    CommitPushed,
    ForcePushed,
    ReviewRequested,
    ReadyForReview,
    Merged,
    Closed,
    Reopened,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineEvent {
    pub id: String,
    pub kind: EventKind,
    pub actor: Option<Actor>,
    pub occurred_at: String,
    /// The commit the event points at, when it has one.
    pub head_sha: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrDetail {
    pub node_id: String,
    pub number: u64,
    pub updated_at: String,
    pub head_sha: String,
    /// The head branch is in a fork.
    pub is_fork: bool,
    /// The description, as Markdown.
    pub body: String,
    pub reviews: Vec<Review>,
    /// The newest threads; `threads_total` counts all.
    pub threads: Vec<Thread>,
    pub threads_total: Option<u64>,
    /// PR-level (issue) comments, the newest.
    pub comments: Vec<Comment>,
    pub comments_total: Option<u64>,
    /// Check runs on the head commit (status contexts are not check runs).
    pub check_runs: Vec<CheckRun>,
    pub events: Vec<TimelineEvent>,
    /// At most `MAX_FILES` changed files, in GitHub's order.
    pub files: Vec<ChangedFile>,
    /// How many files the PR changes in all; above `files.len()` when the
    /// list was truncated to one page.
    pub files_total: u64,
}

impl PrDetail {
    /// True when the PR changes more files than `files` holds.
    pub fn files_truncated(&self) -> bool {
        self.files_total > self.files.len() as u64
    }
}

// Wire shapes. List entries are non-optional: a null entry is a Parse
// error, never skipped and never a panic.

/// A GraphQL node id field: present, a string, non-empty.
fn node_id<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let s = String::deserialize(d)?;
    if s.trim().is_empty() {
        return Err(serde::de::Error::custom("empty node id"));
    }
    Ok(s)
}

#[derive(Deserialize)]
struct Nodes<T> {
    nodes: Vec<T>,
}
/// A list that also says how many there are in all.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Counted<T> {
    #[serde(default)]
    total_count: Option<u64>,
    nodes: Vec<T>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireFiles {
    total_count: u64,
    nodes: Vec<ChangedFile>,
}
#[derive(Deserialize)]
struct WireActor {
    #[serde(rename = "__typename")]
    typename: String,
    login: String,
}
impl From<WireActor> for Actor {
    fn from(a: WireActor) -> Self {
        Actor {
            is_bot: a.typename == "Bot",
            login: if a.typename == "Bot" {
                bot_login(a.login)
            } else {
                a.login
            },
        }
    }
}
#[derive(Deserialize)]
struct Oid {
    oid: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireReview {
    #[serde(deserialize_with = "node_id")]
    id: String,
    state: ReviewState,
    submitted_at: Option<String>,
    #[serde(default)]
    body: String,
    author: Option<WireActor>,
    commit: Option<Oid>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireComment {
    #[serde(deserialize_with = "node_id")]
    id: String,
    body_text: String,
    #[serde(default)]
    body: Option<String>,
    url: String,
    created_at: String,
    author: Option<WireActor>,
}
impl From<WireComment> for Comment {
    fn from(c: WireComment) -> Self {
        Comment {
            id: c.id,
            author: c.author.map(Actor::from),
            body: c.body_text,
            markdown: c.body,
            url: c.url,
            created_at: c.created_at,
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireThread {
    #[serde(deserialize_with = "node_id")]
    id: String,
    path: String,
    line: Option<i64>,
    start_line: Option<i64>,
    diff_side: Option<String>,
    start_diff_side: Option<String>,
    is_resolved: bool,
    is_outdated: bool,
    comments: Nodes<WireComment>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireCheckRun {
    #[serde(deserialize_with = "node_id")]
    id: String,
    name: String,
    status: String,
    conclusion: Option<String>,
    details_url: Option<String>,
    completed_at: Option<String>,
}
#[derive(Deserialize)]
#[serde(tag = "__typename")]
enum WireContext {
    CheckRun(WireCheckRun),
    /// Commit statuses (and any future context type) are not check runs.
    #[serde(other)]
    Other,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireRollup {
    contexts: Nodes<WireContext>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireHeadCommit {
    status_check_rollup: Option<WireRollup>,
}
#[derive(Deserialize)]
struct WirePrCommit {
    commit: WireHeadCommit,
}
#[derive(Deserialize)]
struct WireUser {
    login: String,
}
#[derive(Deserialize)]
struct WireGitActor {
    user: Option<WireUser>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireTimelineCommit {
    oid: String,
    committed_date: String,
    author: Option<WireGitActor>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireEvent {
    #[serde(deserialize_with = "node_id")]
    id: String,
    created_at: String,
    actor: Option<WireActor>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireForcePush {
    #[serde(flatten)]
    ev: WireEvent,
    after_commit: Option<Oid>,
}
#[derive(Deserialize)]
struct WireMerged {
    #[serde(flatten)]
    ev: WireEvent,
    commit: Option<Oid>,
}
#[derive(Deserialize)]
struct WirePushedCommit {
    #[serde(deserialize_with = "node_id")]
    id: String,
    commit: WireTimelineCommit,
}
#[derive(Deserialize)]
#[serde(tag = "__typename")]
enum WireTimelineItem {
    PullRequestCommit(WirePushedCommit),
    HeadRefForcePushedEvent(WireForcePush),
    ReviewRequestedEvent(WireEvent),
    ReadyForReviewEvent(WireEvent),
    MergedEvent(WireMerged),
    ClosedEvent(WireEvent),
    ReopenedEvent(WireEvent),
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WirePr {
    #[serde(deserialize_with = "node_id")]
    id: String,
    number: u64,
    updated_at: String,
    head_ref_oid: String,
    #[serde(default)]
    is_cross_repository: bool,
    #[serde(default)]
    body: String,
    reviews: Nodes<WireReview>,
    review_threads: Counted<WireThread>,
    comments: Counted<WireComment>,
    files: WireFiles,
    commits: Nodes<WirePrCommit>,
    timeline_items: Nodes<WireTimelineItem>,
}

fn event(ev: WireEvent, kind: EventKind, head_sha: Option<String>) -> TimelineEvent {
    TimelineEvent {
        id: ev.id,
        kind,
        actor: ev.actor.map(Actor::from),
        occurred_at: ev.created_at,
        head_sha,
    }
}

impl From<WireTimelineItem> for TimelineEvent {
    fn from(t: WireTimelineItem) -> Self {
        use EventKind as K;
        match t {
            WireTimelineItem::PullRequestCommit(c) => TimelineEvent {
                id: c.id,
                kind: K::CommitPushed,
                actor: c.commit.author.and_then(|a| a.user).map(|u| Actor {
                    login: u.login,
                    is_bot: false,
                }),
                occurred_at: c.commit.committed_date,
                head_sha: Some(c.commit.oid),
            },
            WireTimelineItem::HeadRefForcePushedEvent(f) => {
                event(f.ev, K::ForcePushed, f.after_commit.map(|o| o.oid))
            }
            WireTimelineItem::ReviewRequestedEvent(e) => event(e, K::ReviewRequested, None),
            WireTimelineItem::ReadyForReviewEvent(e) => event(e, K::ReadyForReview, None),
            WireTimelineItem::MergedEvent(m) => event(m.ev, K::Merged, m.commit.map(|o| o.oid)),
            WireTimelineItem::ClosedEvent(e) => event(e, K::Closed, None),
            WireTimelineItem::ReopenedEvent(e) => event(e, K::Reopened, None),
        }
    }
}

impl From<WirePr> for PrDetail {
    fn from(w: WirePr) -> Self {
        let head = w.commits.nodes.into_iter().next_back();
        let check_runs = head
            .and_then(|c| c.commit.status_check_rollup)
            .map(|r| r.contexts.nodes)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|c| match c {
                WireContext::CheckRun(r) => Some(CheckRun {
                    id: r.id,
                    name: r.name,
                    status: r.status,
                    conclusion: r.conclusion,
                    details_url: r.details_url,
                    completed_at: r.completed_at,
                }),
                WireContext::Other => None,
            })
            .collect();
        PrDetail {
            node_id: w.id,
            number: w.number,
            updated_at: w.updated_at,
            head_sha: w.head_ref_oid,
            is_fork: w.is_cross_repository,
            body: w.body,
            threads_total: w.review_threads.total_count,
            comments_total: w.comments.total_count,
            reviews: w
                .reviews
                .nodes
                .into_iter()
                .map(|r| Review {
                    id: r.id,
                    author: r.author.map(Actor::from),
                    state: r.state,
                    commit_sha: r.commit.map(|c| c.oid),
                    submitted_at: r.submitted_at,
                    body: r.body,
                })
                .collect(),
            threads: w
                .review_threads
                .nodes
                .into_iter()
                .map(|t| Thread {
                    id: t.id,
                    path: t.path,
                    line: t.line,
                    old_side: t.diff_side.as_deref() == Some("LEFT"),
                    start_line: t.start_line,
                    start_old_side: t.start_diff_side.as_deref() == Some("LEFT"),
                    is_resolved: t.is_resolved,
                    is_outdated: t.is_outdated,
                    comments: t.comments.nodes.into_iter().map(Comment::from).collect(),
                })
                .collect(),
            comments: w.comments.nodes.into_iter().map(Comment::from).collect(),
            check_runs,
            events: w
                .timeline_items
                .nodes
                .into_iter()
                .map(TimelineEvent::from)
                .collect(),
            files: w.files.nodes,
            files_total: w.files.total_count,
        }
    }
}

fn parse_err<T>(msg: String) -> Result<T, GhError> {
    Err(GhError::Parse(msg))
}

/// Parse a batch response for `ids` (in request order) into one `PrDetail`
/// per id. A GraphQL `errors` array is `GraphQl`; a missing `data` object,
/// a missing or null alias, an alias whose PR id differs from the one asked
/// for, a missing, null or inconsistent `files` node, an unexpected extra
/// alias, or any wrong shape is `Parse`.
pub fn parse_batch(ids: &[&str], v: &Value) -> Result<Vec<PrDetail>, GhError> {
    parse_batch_skipping(ids, v, &HashSet::new())
}

/// The aliases a partial answer lacks because the PR is gone or hidden from
/// this account; `None` when any error is about something else.
fn unavailable(v: &Value) -> Option<HashSet<String>> {
    let errors = v.get("errors")?.as_array()?;
    let data = v.get("data")?.as_object()?;
    errors
        .iter()
        .map(|e| {
            let kind = e.get("type")?.as_str()?;
            let path = e.get("path")?.as_array()?;
            let alias = path.first()?.as_str()?;
            (matches!(kind, "NOT_FOUND" | "FORBIDDEN")
                && path.len() == 1
                && data.get(alias)?.is_null())
            .then(|| alias.to_string())
        })
        .collect()
}

/// [`parse_batch`] without the aliases in `skip`.
fn parse_batch_skipping(
    ids: &[&str],
    v: &Value,
    skip: &HashSet<String>,
) -> Result<Vec<PrDetail>, GhError> {
    if skip.is_empty()
        && let Some(errs) = v.get("errors").and_then(Value::as_array)
    {
        return Err(GhError::GraphQl(
            errs.iter().map(|e| e.to_string()).collect(),
        ));
    }
    let Some(data) = v.get("data").and_then(Value::as_object) else {
        return parse_err("detail response has no data object".into());
    };
    let wanted: HashSet<String> = (0..ids.len()).map(alias).collect();
    if let Some(extra) = data.keys().find(|k| !wanted.contains(*k)) {
        return parse_err(format!("unexpected alias {extra} in detail response"));
    }
    let mut out = Vec::with_capacity(ids.len());
    for (i, id) in ids.iter().enumerate() {
        let a = alias(i);
        if skip.contains(&a) {
            continue;
        }
        let node = match data.get(&a) {
            None => return parse_err(format!("PR {id} ({a}) missing from response")),
            Some(Value::Null) => return parse_err(format!("PR {id} ({a}) is null")),
            Some(n) => n,
        };
        let pr = WirePr::deserialize(node).map_err(|e| GhError::Parse(format!("{a}: {e}")))?;
        if pr.id != *id {
            return parse_err(format!("{a} holds PR {} but {id} was asked for", pr.id));
        }
        let (rows, total) = (pr.files.nodes.len(), pr.files.total_count);
        if rows > MAX_FILES || total < rows as u64 {
            return parse_err(format!("{a}: {rows} file rows but totalCount {total}"));
        }
        out.push(PrDetail::from(pr));
    }
    Ok(out)
}

/// gh's words for a PR that is gone or hidden from this account.
fn about_one_pr(e: &GhError) -> bool {
    let text = match e {
        GhError::Network(m) => m.to_ascii_lowercase(),
        GhError::GraphQl(m) => m.join(" ").to_ascii_lowercase(),
        _ => return false,
    };
    ["could not resolve", "saml", "not accessible"]
        .iter()
        .any(|w| text.contains(w))
}

/// Fetch one batch: validate the ids, send one query, parse every alias.
/// An invalid batch is refused before `gh` is called.
pub async fn fetch_batch<C: GhClient>(c: &C, ids: &[&str]) -> Result<Vec<PrDetail>, GhError> {
    let (query, vars) = batch_request(ids)?;
    let refs: Vec<(&str, &str)> = vars.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let strict = match c.graphql(&query, &refs).await {
        Ok(v) => parse_batch(ids, &v),
        Err(e) => Err(e),
    };
    let e = match strict {
        Ok(prs) => return Ok(prs),
        Err(e) if about_one_pr(&e) => e,
        Err(e) => return Err(e),
    };
    // One PR that is gone or hidden fails the whole answer: ask again for
    // what can be read and keep the rest.
    let Ok(v) = c.graphql_partial(&query, &refs).await else {
        return Err(e);
    };
    match unavailable(&v) {
        Some(skip) if !skip.is_empty() => parse_batch_skipping(ids, &v, &skip),
        _ => Err(e),
    }
}

#[cfg(test)]
mod unavailable_tests {
    use super::*;
    use serde_json::json;

    /// `gh api graphql` with one PR gone: it fails, but a partial read works.
    struct OneGone(Value);
    impl GhClient for OneGone {
        async fn auth_status(&self) -> Result<String, GhError> {
            Err(GhError::GhMissing)
        }
        async fn viewer(&self) -> Result<Value, GhError> {
            Err(GhError::GhMissing)
        }
        async fn graphql(&self, _: &str, _: &[(&str, &str)]) -> Result<Value, GhError> {
            Err(GhError::Network("gh: could not resolve to a node".into()))
        }
        async fn graphql_partial(&self, _: &str, _: &[(&str, &str)]) -> Result<Value, GhError> {
            Ok(self.0.clone())
        }
        async fn rate_limit(&self) -> Result<Value, GhError> {
            Err(GhError::GhMissing)
        }
        async fn my_teams(&self, _: u32) -> Result<Value, GhError> {
            Err(GhError::GhMissing)
        }
    }

    #[tokio::test]
    async fn a_batch_of_only_gone_prs_stores_nothing_and_succeeds() {
        let gone = OneGone(
            json!({"data": {"p0": null}, "errors": [{"type": "NOT_FOUND", "path": ["p0"]}]}),
        );
        assert_eq!(fetch_batch(&gone, &["PR_a"]).await.map(|v| v.len()), Ok(0));
    }

    #[test]
    fn only_gone_or_hidden_prs_may_be_skipped() {
        let v = json!({"data": {"p0": null, "p1": {}}, "errors": [{"type": "NOT_FOUND", "path": ["p0"]}]});
        assert_eq!(unavailable(&v), Some(HashSet::from(["p0".to_string()])));
        for e in [
            json!({"type": "RATE_LIMITED"}),
            json!({"type": "NOT_FOUND", "path": ["p1"]}),
            json!({"type": "FORBIDDEN", "path": ["p0", "files"]}),
        ] {
            let v = json!({"data": {"p0": null, "p1": {}}, "errors": [e]});
            assert_eq!(unavailable(&v), None);
        }
        let ok = parse_batch_skipping(&["PR_a"], &v, &HashSet::from(["p0".to_string()]));
        assert!(
            ok.is_err(),
            "an alias that was not asked for is still refused"
        );
    }
}
