//! Closure state by node id (S4, S11): one read-only GraphQL query asks a
//! bounded batch of PRs for `state`, `merged`, `mergedAt` and `closedAt`,
//! one alias (`c0`, `c1`, ...) per id. Unlike `detail::parse_batch`, a null
//! node (deleted PR, lost access) is a per-id `NotFound`, so one bad id
//! never fails its batch-mates.
//!
//! Ids follow the same rules as `detail`: pinned alphabet (`node_id_ok`),
//! 1..=`MAX_BATCH` per query, no duplicates, every id a `$idN: ID!`
//! variable, and an invalid batch is refused before `gh` is spawned.
//!
//! Errors: GitHub answers a null node with partial data plus an `errors`
//! entry `{"type": "NOT_FOUND", "path": ["cN"]}` (`FORBIDDEN` for a node
//! the viewer lost access to). Such an entry, pointing at exactly one
//! requested alias whose data is null, reads as `NotFound` for that alias.
//! Any other error (no path, a nested path, an unknown alias, a type other
//! than those two, or data present for the alias) fails the whole batch:
//! `RateLimited` for a rate-limit error, `GraphQl` otherwise.
//!
//! Rate-limit reset: GitHub's GraphQL `RATE_LIMITED` error carries only a
//! `type` and a `message`; the reset time lives in the `rateLimit` object
//! (`resetAt`) or the `x-ratelimit-reset` header, neither of which this
//! query asks for. So `RateLimited.reset` is the epoch of a `resetAt` the
//! body actually provides (an error's `extensions.resetAt` or `resetAt`,
//! else `data.rateLimit.resetAt`), validated strictly as GitHub's
//! `YYYY-MM-DDTHH:MM:SSZ` DateTime, and 0 otherwise. Free text (the
//! message) is never read for a number.

use super::{
    client::GhClient,
    detail::{MAX_BATCH, node_id_ok},
    error::GhError,
};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::collections::HashSet;

/// The response alias for the id at `i` in the batch.
pub fn alias(i: usize) -> String {
    format!("c{i}")
}

/// Fields asked of every node. `__typename` and `id` are asked of any node
/// type so an alias can be checked against the id it was asked for and a
/// non-PR id is recognised; the state fields only exist on PullRequest.
pub const CLOSURE_SELECTION: &str =
    "{ __typename id ... on PullRequest { state merged mergedAt closedAt } }";

/// The query for a batch of `n` ids: `$id0..$id{n-1}` declared as `ID!`,
/// one `cN: node(id: $idN) { ... }` alias each. Depends only on `n`.
pub fn closure_query(n: usize) -> Result<String, GhError> {
    if !(1..=MAX_BATCH).contains(&n) {
        return Err(GhError::Forbidden(format!(
            "closure batch must hold 1..={MAX_BATCH} PRs"
        )));
    }
    let decls: Vec<String> = (0..n).map(|i| format!("$id{i}: ID!")).collect();
    let fields: Vec<String> = (0..n)
        .map(|i| format!("{}: node(id: $id{i}) {CLOSURE_SELECTION}", alias(i)))
        .collect();
    Ok(format!(
        "query({}) {{ {} }}",
        decls.join(", "),
        fields.join(" ")
    ))
}

/// Query and variables for a batch. Refuses (with nothing built) an empty
/// or oversized batch, a duplicate, or any id outside the pinned alphabet.
pub fn closure_request(ids: &[&str]) -> Result<(String, Vec<(String, String)>), GhError> {
    let query = closure_query(ids.len())?;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PrState {
    Open,
    Closed,
    Merged,
}

/// What the query learned about one requested id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Closure {
    /// A PullRequest. `merged_at` is set exactly when MERGED; `closed_at`
    /// is set when CLOSED or MERGED.
    Found {
        state: PrState,
        merged_at: Option<String>,
        closed_at: Option<String>,
    },
    /// The node is null: deleted, or no longer visible to the viewer.
    NotFound,
    /// The id resolves to a node that is not a PullRequest (an Issue, ...).
    NotPullRequest { typename: String },
}

/// One requested id and its outcome, in request order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeClosure {
    pub node_id: String,
    pub closure: Closure,
}

fn parse_err<T>(msg: String) -> Result<T, GhError> {
    Err(GhError::Parse(msg))
}

/// Error types GitHub uses for a node that resolves to null.
const NULL_NODE_ERROR_TYPES: &[&str] = &["NOT_FOUND", "FORBIDDEN"];

/// The alias index a per-node null error points at, or `None` when the
/// error is anything else (and so fails the batch).
fn null_node_error(e: &Value, n: usize) -> Option<usize> {
    let ty = e.get("type")?.as_str()?;
    if !NULL_NODE_ERROR_TYPES.contains(&ty) {
        return None;
    }
    match e.get("path")?.as_array()?.as_slice() {
        [Value::String(a)] => (0..n).find(|&i| alias(i) == *a),
        _ => None,
    }
}

fn is_rate_limit_error(e: &Value) -> bool {
    e.get("type").and_then(Value::as_str) == Some("RATE_LIMITED")
        || e.get("message")
            .and_then(Value::as_str)
            .is_some_and(|m| m.to_ascii_lowercase().contains("rate limit"))
}

/// Epoch seconds of a strict GitHub DateTime `YYYY-MM-DDTHH:MM:SSZ`
/// (UTC, no fraction, no offset, 1970..=9999, real calendar day). Anything
/// else is `None`; nothing is guessed.
pub fn parse_reset_at(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() != 20 {
        return None;
    }
    for (i, &c) in b.iter().enumerate() {
        let ok = match i {
            4 | 7 => c == b'-',
            10 => c == b'T',
            13 | 16 => c == b':',
            19 => c == b'Z',
            _ => c.is_ascii_digit(),
        };
        if !ok {
            return None;
        }
    }
    let num = |r: std::ops::Range<usize>| -> i64 {
        b[r].iter().fold(0, |n, &c| n * 10 + i64::from(c - b'0'))
    };
    let (y, mo, d) = (num(0..4), num(5..7), num(8..10));
    let (h, mi, sec) = (num(11..13), num(14..16), num(17..19));
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let dim = match mo {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if y < 1970 || !(1..=dim).contains(&d) || h > 23 || mi > 59 || sec > 59 {
        return None;
    }
    // Days from civil (Howard Hinnant), proleptic Gregorian.
    let yy = if mo <= 2 { y - 1 } else { y };
    let era = yy / 400;
    let yoe = yy - era * 400;
    let mp = (mo + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + h * 3600 + mi * 60 + sec)
}

/// The reset a rate-limited body provides, or 0. Sources, in order: a
/// rate-limit error's `extensions.resetAt` or `resetAt`, then
/// `data.rateLimit.resetAt`. Each must be a strict DateTime string; a
/// malformed or non-string value counts as absent.
pub fn rate_limit_reset(v: &Value) -> i64 {
    let strict = |x: Option<&Value>| x.and_then(Value::as_str).and_then(parse_reset_at);
    let from_errors = v
        .get("errors")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|e| is_rate_limit_error(e))
        .find_map(|e| {
            strict(e.get("extensions").and_then(|x| x.get("resetAt")))
                .or_else(|| strict(e.get("resetAt")))
        });
    from_errors
        .or_else(|| {
            strict(
                v.get("data")
                    .and_then(|d| d.get("rateLimit"))
                    .and_then(|r| r.get("resetAt")),
            )
        })
        .unwrap_or(0)
}

/// A string field that must be present (null allowed): `Ok(None)` for null.
fn opt_str(m: &Map<String, Value>, k: &str, a: &str) -> Result<Option<String>, GhError> {
    match m.get(k) {
        None => parse_err(format!("{a}: missing {k}")),
        Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(Some(s.clone())),
        Some(other) => parse_err(format!("{a}: {k} is not a timestamp: {other}")),
    }
}

/// Parse one non-null node asked for as `id` under alias `a`.
fn parse_node(id: &str, a: &str, node: &Value) -> Result<Closure, GhError> {
    let Some(m) = node.as_object() else {
        return parse_err(format!("{a}: node is not an object"));
    };
    let typename = match m.get("__typename") {
        Some(Value::String(t)) if !t.is_empty() => t.as_str(),
        _ => return parse_err(format!("{a}: missing __typename")),
    };
    match m.get("id") {
        Some(Value::String(got)) if got == id => {}
        Some(Value::String(got)) => {
            return parse_err(format!("{a} holds node {got} but {id} was asked for"));
        }
        _ => return parse_err(format!("{a}: missing node id")),
    }
    if typename != "PullRequest" {
        return Ok(Closure::NotPullRequest {
            typename: typename.to_string(),
        });
    }
    let state = match m.get("state") {
        Some(v) => PrState::deserialize(v).map_err(|e| GhError::Parse(format!("{a}: {e}")))?,
        None => return parse_err(format!("{a}: missing state")),
    };
    let Some(merged) = m.get("merged").and_then(Value::as_bool) else {
        return parse_err(format!("{a}: merged is not a boolean"));
    };
    let merged_at = opt_str(m, "mergedAt", a)?;
    let closed_at = opt_str(m, "closedAt", a)?;
    let consistent = match state {
        PrState::Open => !merged && merged_at.is_none() && closed_at.is_none(),
        PrState::Closed => !merged && merged_at.is_none() && closed_at.is_some(),
        PrState::Merged => merged && merged_at.is_some() && closed_at.is_some(),
    };
    if !consistent {
        return parse_err(format!(
            "{a}: state {state:?} disagrees with merged/mergedAt/closedAt"
        ));
    }
    Ok(Closure::Found {
        state,
        merged_at,
        closed_at,
    })
}

/// Parse a batch response for `ids` (in request order) into one
/// `NodeClosure` per id. See the module docs for how `errors` is read.
/// A missing `data` object, a missing alias, an alias nobody asked for, an
/// alias holding another id, or any wrong shape is `Parse`.
pub fn parse_closures(ids: &[&str], v: &Value) -> Result<Vec<NodeClosure>, GhError> {
    let n = ids.len();
    let mut null_errors: HashSet<usize> = HashSet::new();
    match v.get("errors") {
        None => {}
        Some(Value::Array(errs)) => {
            let mut fatal = Vec::new();
            let mut rate_limited = false;
            for e in errs {
                match null_node_error(e, n) {
                    Some(i) => {
                        null_errors.insert(i);
                    }
                    None => {
                        rate_limited |= is_rate_limit_error(e);
                        fatal.push(e.to_string());
                    }
                }
            }
            if rate_limited {
                return Err(GhError::RateLimited {
                    reset: rate_limit_reset(v),
                });
            }
            if !fatal.is_empty() {
                return Err(GhError::GraphQl(fatal));
            }
        }
        Some(other) => return parse_err(format!("errors is not an array: {other}")),
    }
    let Some(data) = v.get("data").and_then(Value::as_object) else {
        return parse_err("closure response has no data object".into());
    };
    let wanted: HashSet<String> = (0..n).map(alias).collect();
    if let Some(extra) = data.keys().find(|k| !wanted.contains(*k)) {
        return parse_err(format!("unexpected alias {extra} in closure response"));
    }
    let mut out = Vec::with_capacity(n);
    for (i, id) in ids.iter().enumerate() {
        let a = alias(i);
        let closure = match data.get(&a) {
            None => return parse_err(format!("PR {id} ({a}) missing from response")),
            Some(Value::Null) => Closure::NotFound,
            Some(_) if null_errors.contains(&i) => {
                return parse_err(format!("{a} reported not found but holds data"));
            }
            Some(node) => parse_node(id, &a, node)?,
        };
        out.push(NodeClosure {
            node_id: id.to_string(),
            closure,
        });
    }
    Ok(out)
}

/// Fetch one batch: validate the ids, send one query, read every alias.
/// An invalid batch is refused before `gh` is called.
pub async fn fetch_closures<C: GhClient>(c: &C, ids: &[&str]) -> Result<Vec<NodeClosure>, GhError> {
    let (query, vars) = closure_request(ids)?;
    let refs: Vec<(&str, &str)> = vars.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    parse_closures(ids, &c.graphql_partial(&query, &refs).await?)
}

/// Fetch any number of ids in batches of at most `MAX_BATCH`, one query
/// each, in order. Each batch has its own result: a refused or failed batch
/// does not stop the next one.
pub async fn fetch_closures_chunked<C: GhClient>(
    c: &C,
    ids: &[&str],
) -> Vec<Result<Vec<NodeClosure>, GhError>> {
    let mut out = Vec::new();
    for chunk in ids.chunks(MAX_BATCH) {
        out.push(fetch_closures(c, chunk).await);
    }
    out
}
