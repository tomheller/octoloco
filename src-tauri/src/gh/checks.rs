//! S25: the head commit's checks by name, so that checks the user ignores
//! (for example an owners check that stays red until a review) can be left
//! out of a PR's CI state. Asked only for red PRs, and only when something is
//! ignored.

use serde_json::Value;

use super::client::GhClient;
use super::error::GhError;

/// PRs per query.
pub const BATCH: usize = 20;

/// One aliased `node` lookup per PR, ids passed as `$id0`, `$id1`, ...
pub fn query(n: usize) -> String {
    let vars: Vec<String> = (0..n).map(|i| format!("$id{i}: ID!")).collect();
    let nodes: Vec<String> = (0..n)
        .map(|i| {
            format!(
                "p{i}: node(id: $id{i}) {{ ... on PullRequest {{ commits(last: 1) {{ nodes {{ commit {{ \
                 statusCheckRollup {{ contexts(first: 100) {{ pageInfo {{ hasNextPage }} nodes {{ __typename \
                 ... on CheckRun {{ name status conclusion checkSuite {{ workflowRun {{ workflow {{ name }} }} }} }} \
                 ... on StatusContext {{ context state }} }} }} }} }} }} }} }} }}"
            )
        })
        .collect();
    format!("query({}) {{ {} }}", vars.join(", "), nodes.join(" "))
}

/// Case-insensitive match where `*` stands for any run of characters.
fn matches(pattern: &str, name: &str) -> bool {
    let pattern = pattern.trim().to_lowercase();
    let name = name.to_lowercase();
    let mut parts = pattern.split('*');
    let Some(mut rest) = parts.next().and_then(|p| name.strip_prefix(p)) else {
        return false;
    };
    let mut parts: Vec<&str> = parts.collect();
    let Some(last) = parts.pop() else {
        return rest.is_empty();
    };
    for p in parts {
        match rest.find(p) {
            Some(i) => rest = &rest[i + p.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

/// Whether the user ignores check `name` of `workflow`. The pull request page
/// shows "workflow / job"; either spelling works.
pub(super) fn is_ignored(ignored: &[String], name: &str, workflow: Option<&str>) -> bool {
    let full = workflow.map(|w| format!("{w} / {name}"));
    ignored
        .iter()
        .any(|p| matches(p, name) || full.as_deref().is_some_and(|f| matches(p, f)))
}

/// The CI state of one PR node without the ignored checks: `FAILURE`,
/// `PENDING` or `SUCCESS`. `None` when it cannot be told (no checks in the
/// answer, or more than one page with nothing red on the first), so the
/// caller keeps GitHub's rollup.
pub fn state_without(node: &Value, ignored: &[String]) -> Option<&'static str> {
    let contexts = node.pointer("/commits/nodes/0/commit/statusCheckRollup/contexts")?;
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).unwrap_or("").to_string();
    let mut pending = false;
    for c in contexts.get("nodes")?.as_array()? {
        let run = c.get("__typename").and_then(Value::as_str) == Some("CheckRun");
        let name = text(c, if run { "name" } else { "context" });
        let flow = c
            .pointer("/checkSuite/workflowRun/workflow/name")
            .and_then(Value::as_str);
        if is_ignored(ignored, &name, flow) {
            continue;
        }
        let (failed, waiting) = if run {
            let done = text(c, "status") == "COMPLETED";
            let failed = matches!(
                text(c, "conclusion").as_str(),
                "FAILURE" | "TIMED_OUT" | "CANCELLED" | "STARTUP_FAILURE" | "ACTION_REQUIRED"
            );
            (done && failed, !done)
        } else {
            let state = text(c, "state");
            (
                matches!(state.as_str(), "FAILURE" | "ERROR"),
                matches!(state.as_str(), "PENDING" | "EXPECTED"),
            )
        };
        if failed {
            return Some("FAILURE");
        }
        pending |= waiting;
    }
    if contexts.pointer("/pageInfo/hasNextPage") != Some(&Value::Bool(false)) {
        return None;
    }
    Some(if pending { "PENDING" } else { "SUCCESS" })
}

/// `state_without` for each of `ids` (at most [`BATCH`]), in order.
pub async fn states_without<C: GhClient>(
    c: &C,
    ids: &[&str],
    ignored: &[String],
) -> Result<Vec<Option<&'static str>>, GhError> {
    // `-F` reads a leading `@` as a file name; real node ids never start so.
    if ids
        .iter()
        .any(|id| !id.starts_with(|ch: char| ch.is_ascii_alphanumeric()))
    {
        return Err(GhError::Parse("malformed node id".into()));
    }
    let keys: Vec<String> = (0..ids.len()).map(|i| format!("id{i}")).collect();
    let vars: Vec<(&str, &str)> = keys
        .iter()
        .map(String::as_str)
        .zip(ids.iter().copied())
        .collect();
    let v = c.graphql(&query(ids.len()), &vars).await?;
    Ok((0..ids.len())
        .map(|i| {
            v.pointer(&format!("/data/p{i}"))
                .and_then(|node| state_without(node, ignored))
        })
        .collect())
}

#[cfg(test)]
#[path = "checks_tests.rs"]
mod checks_tests;
