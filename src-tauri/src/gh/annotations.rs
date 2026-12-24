//! U73: what the failing checks of a PR's head commit say about lines.

use serde_json::Value;

use super::checks::is_ignored;
use super::client::GhClient;
use super::error::GhError;

/// More than this per PR is noise; the check itself has the rest.
const MOST: usize = 200;
const LONGEST: usize = 4000;

pub const QUERY: &str = "query($id: ID!) { node(id: $id) { ... on PullRequest { \
commits(last: 1) { nodes { commit { oid statusCheckRollup { contexts(first: 100) { nodes { __typename \
... on CheckRun { name status conclusion detailsUrl \
checkSuite { workflowRun { workflow { name } } } \
annotations(first: 50) { nodes { annotationLevel path title message \
location { start { line } end { line } } } } } } } } } } } } } }";

/// One message of a check about a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Annotation {
    pub check: String,
    pub url: Option<String>,
    /// False for a warning.
    pub failure: bool,
    pub path: String,
    pub start: u32,
    pub end: u32,
    pub title: String,
    pub message: String,
}

fn text(v: &Value) -> String {
    v.as_str()
        .unwrap_or("")
        .trim()
        .chars()
        .take(LONGEST)
        .collect()
}

/// The head commit and its failing checks' messages. `None` when the answer
/// has no such commit.
pub fn parse(v: &Value, ignored: &[String]) -> Option<(String, Vec<Annotation>)> {
    let commit = v.pointer("/data/node/commits/nodes/0/commit")?;
    let head = commit["oid"].as_str()?.to_string();
    let mut out: Vec<Annotation> = Vec::new();
    let runs = commit.pointer("/statusCheckRollup/contexts/nodes");
    for run in runs.and_then(Value::as_array).into_iter().flatten() {
        let failed = matches!(
            run["conclusion"].as_str(),
            Some("FAILURE" | "TIMED_OUT" | "ACTION_REQUIRED")
        );
        let name = text(&run["name"]);
        let flow = run
            .pointer("/checkSuite/workflowRun/workflow/name")
            .and_then(Value::as_str);
        if !failed || is_ignored(ignored, &name, flow) {
            continue;
        }
        let url = run["detailsUrl"].as_str();
        let notes = run.pointer("/annotations/nodes").and_then(Value::as_array);
        for n in notes.into_iter().flatten() {
            let failure = match n["annotationLevel"].as_str() {
                Some("FAILURE") => true,
                Some("WARNING") => false,
                _ => continue,
            };
            let path = text(&n["path"]);
            // GitHub puts "exit code 1" and the like on the folder `.github`.
            if path.is_empty() || path == ".github" {
                continue;
            }
            let line = |p: &str| {
                n.pointer(p)
                    .and_then(Value::as_u64)
                    .and_then(|l| u32::try_from(l).ok())
                    .unwrap_or(0)
            };
            let start = line("/location/start/line").max(1);
            let a = Annotation {
                check: name.clone(),
                url: url.map(str::to_string),
                failure,
                path,
                start,
                end: line("/location/end/line").max(start),
                title: text(&n["title"]),
                message: text(&n["message"]),
            };
            // The same check on several systems says the same thing.
            let twice = out.iter().any(|o| {
                (&o.path, o.start, o.end, &o.message) == (&a.path, a.start, a.end, &a.message)
            });
            if !twice {
                out.push(a);
            }
        }
    }
    // Failures first when there are too many, then as they come in the files.
    out.sort_by_key(|a| !a.failure);
    out.truncate(MOST);
    out.sort_by(|a, b| (&a.path, a.start).cmp(&(&b.path, b.start)));
    Some((head, out))
}

pub async fn read<C: GhClient>(
    c: &C,
    pr_id: &str,
    ignored: &[String],
) -> Result<(String, Vec<Annotation>), GhError> {
    let v = c.graphql_partial(QUERY, &[("id", pr_id)]).await?;
    parse(&v, ignored).ok_or_else(|| GhError::Parse("no head commit".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn note(level: &str, path: &str, line: u32, message: &str) -> Value {
        json!({"annotationLevel": level, "path": path, "title": null, "message": message,
            "location": {"start": {"line": line}, "end": {"line": line}}})
    }
    fn run(name: &str, conclusion: &str, notes: &[Value]) -> Value {
        json!({"__typename": "CheckRun", "name": name, "status": "COMPLETED",
            "conclusion": conclusion, "detailsUrl": "https://github.com/x",
            "checkSuite": {"workflowRun": {"workflow": {"name": "CI"}}},
            "annotations": {"nodes": notes}})
    }
    fn answer(runs: &[Value]) -> Value {
        json!({"data": {"node": {"commits": {"nodes": [{"commit": {"oid": "abc",
            "statusCheckRollup": {"contexts": {"nodes": runs}}}}]}}}})
    }

    #[test]
    fn keeps_what_failing_checks_say_about_files() {
        let v = answer(&[
            run(
                "lint",
                "FAILURE",
                &[
                    note("WARNING", "b.ts", 4, "unused"),
                    note("FAILURE", "a.ts", 9, "wrong"),
                    note("FAILURE", ".github", 5, "exit code 1"),
                    note("NOTICE", "a.ts", 1, "hello"),
                ],
            ),
            run(
                "lint (windows)",
                "FAILURE",
                &[note("FAILURE", "a.ts", 9, "wrong")],
            ),
            run("fine", "SUCCESS", &[note("WARNING", "a.ts", 2, "meh")]),
            run("owners", "FAILURE", &[note("FAILURE", "a.ts", 3, "ask")]),
            json!({"__typename": "StatusContext"}),
        ]);
        let (head, got) = parse(&v, &["CI / own*".into()]).unwrap();
        assert_eq!(head, "abc");
        let got: Vec<_> = got
            .iter()
            .map(|a| (a.path.as_str(), a.start, a.failure, a.check.as_str()))
            .collect();
        assert_eq!(got, [("a.ts", 9, true, "lint"), ("b.ts", 4, false, "lint")]);
    }

    #[test]
    fn a_pr_without_checks_has_none_and_a_missing_pr_is_an_error() {
        let v = json!({"data": {"node": {"commits": {"nodes": [{"commit": {"oid": "abc",
            "statusCheckRollup": null}}]}}}});
        assert_eq!(parse(&v, &[]), Some(("abc".into(), vec![])));
        assert_eq!(parse(&json!({"data": {"node": null}}), &[]), None);
    }
}
