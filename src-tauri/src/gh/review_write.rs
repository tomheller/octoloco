//! Submitting a review (R5): the only thing the app ever writes to GitHub.
//!
//! Four fixed mutations, each taking one `$input`. A review with comments is
//! first created unsubmitted (only its author can see it), checked, completed
//! and then submitted; when anything goes wrong on the way it is deleted
//! again. So a review arrives whole or not at all. When a call's outcome is
//! unknown (the connection broke after sending) GitHub is asked what is
//! there, and nothing is ever sent twice.

use super::{client::GhClient, error::GhError};
use serde_json::{Value, json};
use std::collections::HashSet;

const CREATE: &str = "mutation OctolocoCreateReview($input: AddPullRequestReviewInput!) { \
addPullRequestReview(input: $input) { pullRequestReview { id state comments { totalCount } } } }";
const ADD_THREAD: &str = "mutation OctolocoAddThread($input: AddPullRequestReviewThreadInput!) { \
addPullRequestReviewThread(input: $input) { thread { id } } }";
const SUBMIT: &str = "mutation OctolocoSubmitReview($input: SubmitPullRequestReviewInput!) { \
submitPullRequestReview(input: $input) { pullRequestReview { id state } } }";
const DELETE: &str = "mutation OctolocoDeleteReview($input: DeletePullRequestReviewInput!) { \
deletePullRequestReview(input: $input) { pullRequestReview { id } } }";

/// Every mutation the app can run; the allow-list compares word for word.
pub const MUTATIONS: &[&str] = &[CREATE, ADD_THREAD, SUBMIT, DELETE];

/// What is on GitHub now: read before sending and when an outcome is unknown.
pub const LOOK: &str = "query($id: ID!) { viewer { login } node(id: $id) { \
... on PullRequest { headRefOid \
reviews(last: 50) { nodes { id state viewerDidAuthor } } \
pending: reviews(last: 5, states: [PENDING]) { nodes { id state viewerDidAuthor } } } } }";

/// One of the four mutations and its input.
#[derive(Debug, Clone, PartialEq)]
pub struct ReviewMutation {
    query: &'static str,
    input: Value,
}

impl ReviewMutation {
    pub fn body(&self) -> Value {
        json!({ "query": self.query, "variables": { "input": self.input } })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Comment,
    Approve,
    RequestChanges,
}

impl Event {
    fn as_str(self) -> &'static str {
        match self {
            Self::Comment => "COMMENT",
            Self::Approve => "APPROVE",
            Self::RequestChanges => "REQUEST_CHANGES",
        }
    }
}

/// A line of one version of a file, counted from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spot {
    pub old: bool,
    pub line: u32,
}

impl Spot {
    fn side(self) -> &'static str {
        if self.old { "LEFT" } else { "RIGHT" }
    }
}

/// One comment: on the lines from the first to the second spot, or on the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutThread {
    pub path: String,
    pub body: String,
    pub lines: Option<(Spot, Spot)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutReview {
    pub pr_id: String,
    /// The commit that was read.
    pub head: String,
    pub event: Event,
    pub body: String,
    pub threads: Vec<OutThread>,
    /// Send even when the PR has newer commits.
    pub anyway: bool,
}

/// Why a review was not submitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendError {
    /// Nothing was sent, or what was sent is gone again.
    NotSent,
    GhMissing,
    /// gh is not signed in, or has no access.
    NotAllowed,
    /// gh answers as someone other than the PR's account.
    WrongAccount,
    /// The PR has commits that were not read.
    Moved,
    /// An unsubmitted review of mine is on GitHub already.
    PendingThere,
    /// GitHub takes no approval or change request on my own PR.
    OwnPr,
    /// GitHub does not take a comment where one was put.
    BadPlace,
    /// GitHub refused for another reason.
    Refused,
    /// An unsubmitted part of it is still on GitHub.
    LeftPending,
    /// It may or may not have arrived.
    Unsure,
}

/// What a mutation came to.
enum Step {
    Done(Value),
    No(SendError),
    /// It may have happened.
    Unknown,
}

fn text_error(msg: &str) -> SendError {
    let m = msg.to_ascii_lowercase();
    if m.contains("your own pull request") {
        SendError::OwnPr
    } else if m.contains("pending review") {
        SendError::PendingThere
    } else if ["line", "path", "diff", "position"]
        .iter()
        .any(|w| m.contains(w))
    {
        SendError::BadPlace
    } else if m.contains("not accessible") || m.contains("permission") || m.contains("saml") {
        SendError::NotAllowed
    } else {
        SendError::Refused
    }
}

fn error_of(v: &Value) -> Option<SendError> {
    let e = v.get("errors")?.as_array()?.first()?;
    if matches!(e["type"].as_str(), Some("FORBIDDEN" | "NOT_FOUND")) {
        return Some(SendError::NotAllowed);
    }
    Some(text_error(e["message"].as_str().unwrap_or("")))
}

async fn run<C: GhClient>(c: &C, query: &'static str, input: Value) -> Step {
    match c.write(&ReviewMutation { query, input }).await {
        Ok(v) => match error_of(&v) {
            Some(e) => Step::No(e),
            None => Step::Done(v),
        },
        Err(GhError::GhMissing) => Step::No(SendError::GhMissing),
        Err(GhError::NotAuthenticated) => Step::No(SendError::NotAllowed),
        Err(GhError::Forbidden(_)) => Step::No(SendError::Refused),
        Err(GhError::RateLimited { .. }) => Step::No(SendError::NotSent),
        Err(GhError::Network(m)) if m.contains("saml") || m.contains("SAML") => {
            Step::No(SendError::NotAllowed)
        }
        Err(GhError::Network(_) | GhError::GraphQl(_) | GhError::Parse(_)) => Step::Unknown,
    }
}

struct Seen {
    login: String,
    head: String,
    /// My reviews as (id, submitted).
    mine: Vec<(String, bool)>,
}

async fn look<C: GhClient>(c: &C, pr_id: &str) -> Result<Seen, SendError> {
    let v = c
        .graphql_partial(LOOK, &[("id", pr_id)])
        .await
        .map_err(|e| match e {
            GhError::GhMissing => SendError::GhMissing,
            GhError::NotAuthenticated => SendError::NotAllowed,
            GhError::Network(m) if m.contains("SAML") => SendError::NotAllowed,
            _ => SendError::NotSent,
        })?;
    let pr = &v["data"]["node"];
    let (Some(login), Some(head)) = (
        v["data"]["viewer"]["login"].as_str(),
        pr["headRefOid"].as_str(),
    ) else {
        return Err(match error_of(&v) {
            Some(SendError::NotAllowed) => SendError::NotAllowed,
            _ => SendError::NotSent,
        });
    };
    let mine = ["reviews", "pending"]
        .iter()
        .filter_map(|k| pr[k]["nodes"].as_array())
        .flatten()
        .filter(|r| r["viewerDidAuthor"] == true)
        .filter_map(|r| Some((r["id"].as_str()?.to_string(), r["state"] != "PENDING")))
        .collect();
    Ok(Seen {
        login: login.into(),
        head: head.into(),
        mine,
    })
}

fn place(t: &OutThread, input: &mut Value) {
    let Some((from, to)) = t.lines else { return };
    input["line"] = to.line.into();
    input["side"] = to.side().into();
    if from != to {
        input["startLine"] = from.line.into();
        input["startSide"] = from.side().into();
    }
}

/// Submits `r` as `login`, the account that owns the PR.
pub async fn send<C: GhClient>(c: &C, login: &str, r: &OutReview) -> Result<(), SendError> {
    let before = look(c, &r.pr_id).await?;
    if !before.login.eq_ignore_ascii_case(login) {
        return Err(SendError::WrongAccount);
    }
    if before.mine.iter().any(|(_, submitted)| !submitted) {
        return Err(SendError::PendingThere);
    }
    if !r.anyway && !before.head.eq_ignore_ascii_case(&r.head) {
        return Err(SendError::Moved);
    }
    let known: HashSet<&str> = before.mine.iter().map(|(id, _)| id.as_str()).collect();

    let mut input = json!({ "pullRequestId": r.pr_id, "commitOID": r.head });
    let whole = r.threads.is_empty();
    if whole {
        input["event"] = r.event.as_str().into();
        if !r.body.is_empty() {
            input["body"] = r.body.as_str().into();
        }
    }
    let on_lines: Vec<Value> = r
        .threads
        .iter()
        .filter(|t| t.lines.is_some())
        .map(|t| {
            let mut v = json!({ "path": t.path, "body": t.body });
            place(t, &mut v);
            v
        })
        .collect();
    let wanted = on_lines.len();
    if wanted > 0 {
        input["threads"] = on_lines.into();
    }

    let id = match run(c, CREATE, input).await {
        Step::No(e) => return Err(e),
        Step::Done(v) => {
            let review = &v["data"]["addPullRequestReview"]["pullRequestReview"];
            let Some(id) = review["id"].as_str() else {
                return Err(SendError::Unsure);
            };
            if whole {
                return Ok(());
            }
            // GitHub has been seen to drop a comment without an error.
            if review["comments"]["totalCount"].as_u64() != u64::try_from(wanted).ok() {
                return Err(undo(c, id, SendError::BadPlace).await);
            }
            id.to_string()
        }
        Step::Unknown => {
            let now = look(c, &r.pr_id).await.map_err(|_| SendError::Unsure)?;
            return match now.mine.iter().find(|(id, _)| !known.contains(id.as_str())) {
                None => Err(SendError::NotSent),
                Some((_, true)) if whole => Ok(()),
                Some((_, true)) => Err(SendError::Unsure),
                Some((id, false)) => Err(undo(c, id, SendError::NotSent).await),
            };
        }
    };

    for t in r.threads.iter().filter(|t| t.lines.is_none()) {
        let input = json!({
            "pullRequestReviewId": id, "path": t.path, "body": t.body, "subjectType": "FILE",
        });
        match run(c, ADD_THREAD, input).await {
            Step::Done(v)
                if v["data"]["addPullRequestReviewThread"]["thread"]["id"].is_string() => {}
            Step::Done(_) => return Err(undo(c, &id, SendError::BadPlace).await),
            Step::No(e) => return Err(undo(c, &id, e).await),
            Step::Unknown => return Err(undo(c, &id, SendError::NotSent).await),
        }
    }

    let mut input = json!({ "pullRequestReviewId": id, "event": r.event.as_str() });
    if !r.body.is_empty() {
        input["body"] = r.body.as_str().into();
    }
    match run(c, SUBMIT, input).await {
        Step::Done(_) => Ok(()),
        Step::No(e) => Err(undo(c, &id, e).await),
        Step::Unknown => {
            let now = look(c, &r.pr_id).await.map_err(|_| SendError::Unsure)?;
            match now.mine.iter().find(|(i, _)| *i == id) {
                Some((_, true)) => Ok(()),
                Some((_, false)) => Err(undo(c, &id, SendError::NotSent).await),
                None => Err(SendError::Unsure),
            }
        }
    }
}

/// Deletes the unsubmitted review this call made; `why` once it is gone.
/// GitHub refuses to delete a submitted one, so this never removes a review
/// anybody saw.
async fn undo<C: GhClient>(c: &C, id: &str, why: SendError) -> SendError {
    match run(c, DELETE, json!({ "pullRequestReviewId": id })).await {
        Step::Done(_) => why,
        _ => SendError::LeftPending,
    }
}
