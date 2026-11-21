//! U9 part 6 (#121): the detail query fetches each PR's changed files in
//! one bounded page, the parser returns typed file rows or a typed error,
//! and a PR with more files than one page reports its total.

use super::{
    allowlist,
    client::{self, FixtureGhClient},
    detail::*,
    detail_tests::minimal_pr,
    error::GhError,
};
use serde_json::{Value, json};

const FILES_ID: &str = "PR_kwDOExAmPlEf1lEs0000001";
const TRUNCATED_ID: &str = "PR_kwDOExAmPlEf1lEs0000002";

fn text(name: &str) -> String {
    std::fs::read_to_string(format!("tests/fixtures/{name}")).unwrap()
}

fn json_of(name: &str) -> Value {
    serde_json::from_str(&text(name)).unwrap()
}

fn file(path: &str, additions: u64, deletions: u64, change_type: ChangeType) -> ChangedFile {
    ChangedFile {
        path: path.into(),
        additions,
        deletions,
        change_type,
    }
}

// --- clause 1: the query requests path, additions, deletions and change type, one bounded page, read-only and allow-listed ---

#[test]
fn files_are_requested_with_every_field_in_one_bounded_page() {
    let sel = format!(
        "files(first: {MAX_FILES}) {{ totalCount nodes {{ path additions deletions changeType }} }}"
    );
    assert_eq!(MAX_FILES, 100, "GitHub's largest page");
    assert_eq!(DETAIL_FRAGMENT.matches("files(").count(), 1);
    assert!(DETAIL_FRAGMENT.contains(&sel), "{DETAIL_FRAGMENT}");
    // One page only: no cursor is ever asked for or sent.
    assert!(!DETAIL_FRAGMENT.contains("after:"));
    assert!(!DETAIL_FRAGMENT.contains("endCursor"));
    for n in 1..=MAX_BATCH {
        let q = batch_query(n).unwrap();
        assert!(q.starts_with("query("), "read-only query");
        assert!(!q.to_ascii_lowercase().contains("mutation"));
    }
}

#[test]
fn files_query_passes_the_allow_list_for_every_batch_size() {
    let ids: Vec<String> = (0..MAX_BATCH)
        .map(|i| format!("PR_kwDOExAmPlEf1lEs{i:07}"))
        .collect();
    for n in 1..=MAX_BATCH {
        let refs: Vec<&str> = ids[..n].iter().map(String::as_str).collect();
        let (q, vars) = batch_request(&refs).unwrap();
        let vars: Vec<(&str, &str)> = vars.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let args = client::graphql_args(&q, &vars);
        assert!(allowlist::check(&args).is_ok(), "n={n}: {args:?}");
    }
}

// --- clause 2: typed file rows; a malformed or missing files node is a typed error, never a panic ---

#[tokio::test]
async fn files_fixture_parses_into_typed_rows() {
    let c = FixtureGhClient {
        files: [("graphql".to_string(), text("detail_files.json"))].into(),
    };
    let got = fetch_batch(&c, &[FILES_ID]).await.unwrap();
    let pr = &got[0];
    assert_eq!(pr.number, 2101);
    assert_eq!(
        pr.files,
        [
            file("src/example_1.ts", 120, 4, ChangeType::Modified),
            file("src/example_new.ts", 58, 0, ChangeType::Added),
            file("src/example_old.ts", 0, 77, ChangeType::Deleted),
            file("src/example_moved.ts", 2, 1, ChangeType::Renamed),
            file("src/example_copy.ts", 0, 0, ChangeType::Copied),
            file("scripts/example.sh", 0, 0, ChangeType::Changed),
        ]
    );
    assert_eq!(pr.files_total, 6);
    assert!(!pr.files_truncated());
}

#[test]
fn change_types_map_to_the_stored_status_words() {
    let all = [
        (ChangeType::Added, "added"),
        (ChangeType::Deleted, "removed"),
        (ChangeType::Modified, "modified"),
        (ChangeType::Renamed, "renamed"),
        (ChangeType::Copied, "copied"),
        (ChangeType::Changed, "changed"),
    ];
    for (t, want) in all {
        assert_eq!(t.as_status(), want);
    }
}

#[test]
fn recorded_batch_carries_files_for_both_prs() {
    let ids = ["PR_kwDOmU2wpYVinhS0oONgVZ", "PR_kwDOBsP5anpqVBHUHyzIIp"];
    let got = parse_batch(&ids, &json_of("detail_batch.json")).unwrap();
    assert_eq!(got[0].files.len(), 3);
    assert_eq!(
        got[0].files[1],
        file("src/example_2.ts", 12, 0, ChangeType::Added)
    );
    assert_eq!(got[1].files_total, 1);
    assert!(got.iter().all(|p| !p.files_truncated()));
}

#[test]
fn an_empty_files_page_is_valid() {
    let got = parse_batch(&[FILES_ID], &json!({"data": {"p0": minimal_pr(FILES_ID)}})).unwrap();
    assert!(got[0].files.is_empty());
    assert_eq!(got[0].files_total, 0);
    assert!(!got[0].files_truncated());
}

#[test]
fn missing_or_malformed_files_nodes_are_parse_errors() {
    let row = json!({"path": "a.ts", "additions": 1, "deletions": 0, "changeType": "ADDED"});
    let too_many = vec![row.clone(); MAX_FILES + 1];
    let cases: Vec<(&str, Option<Value>)> = vec![
        ("/files", None),
        ("/files", Some(json!(null))),
        ("/files", Some(json!([]))),
        ("/files", Some(json!({"nodes": []}))),
        ("/files", Some(json!({"totalCount": 0}))),
        ("/files", Some(json!({"totalCount": 0, "nodes": null}))),
        ("/files/totalCount", Some(json!(-1))),
        ("/files/totalCount", Some(json!("3"))),
        ("/files/nodes", Some(json!([null]))),
        ("/files/nodes", Some(json!([{"path": "a.ts"}]))),
        (
            "/files/nodes",
            Some(json!([{"path": "a.ts", "additions": 1, "deletions": 0, "changeType": "MOVED"}])),
        ),
        (
            "/files/nodes",
            Some(json!([{"path": null, "additions": 1, "deletions": 0, "changeType": "ADDED"}])),
        ),
        (
            "/files/nodes",
            Some(json!([{"path": "a.ts", "additions": -2, "deletions": 0, "changeType": "ADDED"}])),
        ),
        // More rows than the total claims, or than one page holds.
        ("/files/nodes", Some(json!([row]))),
        (
            "/files",
            Some(json!({"totalCount": 500, "nodes": too_many})),
        ),
    ];
    for (ptr, val) in cases {
        let mut pr = minimal_pr(FILES_ID);
        match &val {
            Some(v) => *pr.pointer_mut(ptr).unwrap() = v.clone(),
            None => {
                pr.as_object_mut().unwrap().remove("files");
            }
        }
        let got =
            std::panic::catch_unwind(|| parse_batch(&[FILES_ID], &json!({"data": {"p0": pr}})));
        assert!(
            matches!(got, Ok(Err(GhError::Parse(_)))),
            "{ptr} = {val:?}: {got:?}"
        );
    }
}

// --- clause 3: a PR with more files than one page reports the total ---

#[test]
fn truncated_fixture_reports_the_total() {
    let got = parse_batch(&[TRUNCATED_ID], &json_of("detail_files_truncated.json")).unwrap();
    let pr = &got[0];
    assert_eq!(pr.files.len(), MAX_FILES);
    assert_eq!(pr.files_total, 312);
    assert!(pr.files_truncated());
    assert_eq!(pr.files[0].path, "src/generated/example_001.ts");
}

#[test]
fn a_full_page_with_an_equal_total_is_not_truncated() {
    let mut v = json_of("detail_files_truncated.json");
    v["data"]["p0"]["files"]["totalCount"] = json!(MAX_FILES);
    let got = parse_batch(&[TRUNCATED_ID], &v).unwrap();
    assert_eq!(got[0].files_total, MAX_FILES as u64);
    assert!(!got[0].files_truncated());
}
