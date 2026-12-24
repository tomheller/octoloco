//! U75: review threads with their comments in full. The sync keeps only the
//! start of each comment as plain text, which loses suggested changes.

use serde_json::Value;

use super::client::GhClient;
use super::error::GhError;

pub const ALL: &str = "query($id: ID!) { node(id: $id) { ... on PullRequest { \
reviewThreads(first: 100) { nodes { id diffSide startDiffSide \
comments(first: 50) { nodes { id body createdAt url author { login } } } } } } } }";

pub const PLACE: &str = "query($id: ID!) { node(id: $id) { ... on PullRequestReviewComment { \
body path line startLine originalLine originalStartLine commit { oid } originalCommit { oid } \
pullRequest { id } } } }";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FullComment {
    pub id: String,
    pub author: Option<String>,
    pub body: String,
    pub at: String,
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FullThread {
    pub id: String,
    /// It is about lines of the new version, so a suggestion can be applied.
    pub new_side: bool,
    pub comments: Vec<FullComment>,
}

/// Lines a comment was written about, at one commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub commit: String,
    pub start: u32,
    pub end: u32,
}

/// One comment, and where it is: now first, then when it was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    pub body: String,
    pub path: String,
    pub places: Vec<Place>,
}

fn string(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string)
}

pub async fn all<C: GhClient>(c: &C, pr_id: &str) -> Result<Vec<FullThread>, GhError> {
    let v = c.graphql_partial(ALL, &[("id", pr_id)]).await?;
    let threads = v
        .pointer("/data/node/reviewThreads/nodes")
        .and_then(Value::as_array)
        .ok_or_else(|| GhError::Parse("no threads".into()))?;
    Ok(threads
        .iter()
        .filter_map(|t| {
            let comments = t.pointer("/comments/nodes")?.as_array()?;
            Some(FullThread {
                id: string(&t["id"])?,
                new_side: t["diffSide"] == "RIGHT" && t["startDiffSide"] != "LEFT",
                comments: comments
                    .iter()
                    .filter_map(|c| {
                        Some(FullComment {
                            id: string(&c["id"])?,
                            author: string(&c["author"]["login"]),
                            body: string(&c["body"])?.replace("\r\n", "\n"),
                            at: string(&c["createdAt"])?,
                            url: string(&c["url"]),
                        })
                    })
                    .collect(),
            })
        })
        .collect())
}

/// Comment `id`, when it belongs to PR `pr_id`.
pub async fn place<C: GhClient>(c: &C, pr_id: &str, id: &str) -> Result<Option<Placed>, GhError> {
    let v = c.graphql_partial(PLACE, &[("id", id)]).await?;
    let n = &v["data"]["node"];
    if n["pullRequest"]["id"] != pr_id {
        return Ok(None);
    }
    let line = |k: &str| n[k].as_u64().and_then(|l| u32::try_from(l).ok());
    let at = |commit: &str, start: &str, end: &str| {
        let end = line(end)?;
        Some(Place {
            commit: string(&n[commit]["oid"])?,
            start: line(start).unwrap_or(end),
            end,
        })
    };
    let (Some(body), Some(path)) = (string(&n["body"]), string(&n["path"])) else {
        return Ok(None);
    };
    Ok(Some(Placed {
        body,
        path,
        places: [
            at("commit", "startLine", "line"),
            at("originalCommit", "originalStartLine", "originalLine"),
        ]
        .into_iter()
        .flatten()
        .collect(),
    }))
}
