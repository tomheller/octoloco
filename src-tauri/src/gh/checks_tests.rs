use serde_json::{Value, json};

use super::*;

fn run(workflow: &str, name: &str, status: &str, conclusion: &str) -> Value {
    json!({"__typename": "CheckRun", "name": name, "status": status, "conclusion": conclusion,
        "checkSuite": {"workflowRun": {"workflow": {"name": workflow}}}})
}
fn pr(more: bool, nodes: Vec<Value>) -> Value {
    json!({"commits": {"nodes": [{"commit": {"statusCheckRollup": {"contexts": {
        "pageInfo": {"hasNextPage": more}, "nodes": nodes}}}}]}})
}
fn owners() -> Value {
    run("Owners", "check-paths", "COMPLETED", "FAILURE")
}
fn state(more: bool, nodes: Vec<Value>, ignored: &str) -> Option<&'static str> {
    state_without(&pr(more, nodes), &[ignored.to_string()])
}

#[test]
fn s25_an_ignored_check_does_not_fail_ci_by_job_or_workflow_slash_job() {
    let green = run("CI", "test", "COMPLETED", "SUCCESS");
    for p in [
        "check-paths",
        "Owners / check-paths",
        "owners*",
        "*paths",
        "CHECK-PATHS",
    ] {
        assert_eq!(
            state(false, vec![owners(), green.clone()], p),
            Some("SUCCESS"),
            "{p}"
        );
    }
    for p in ["check", "paths", "Owners"] {
        assert_eq!(
            state(false, vec![owners(), green.clone()], p),
            Some("FAILURE"),
            "{p}"
        );
    }
}

#[test]
fn s25_other_checks_still_count() {
    let red = run("CI", "test", "COMPLETED", "TIMED_OUT");
    let running = run("CI", "build", "IN_PROGRESS", "");
    let status = json!({"__typename": "StatusContext", "context": "ci/legacy", "state": "ERROR"});
    assert_eq!(
        state(false, vec![owners(), red], "check-paths"),
        Some("FAILURE")
    );
    assert_eq!(
        state(false, vec![owners(), running], "check-paths"),
        Some("PENDING")
    );
    assert_eq!(
        state(false, vec![status.clone()], "check-paths"),
        Some("FAILURE")
    );
    assert_eq!(state(false, vec![status], "ci/*"), Some("SUCCESS"));
}

#[test]
fn s25_an_answer_that_cannot_be_judged_keeps_the_rollup() {
    assert_eq!(state(true, vec![owners()], "check-paths"), None);
    assert_eq!(state_without(&Value::Null, &[]), None);
}

#[test]
fn s25_the_query_has_one_alias_and_variable_per_pr() {
    let q = query(2);
    assert!(q.starts_with("query($id0: ID!, $id1: ID!) { p0: node(id: $id0)"));
    assert!(q.contains("p1: node(id: $id1)") && !q.contains("mutation"));
    assert_eq!(q.matches('{').count(), q.matches('}').count());
}
