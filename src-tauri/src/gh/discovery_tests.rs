//! S6 discovery: query building, pagination and hostile-input parsing.

use super::{
    allowlist,
    client::{GhClient, graphql_args},
    discovery::*,
    error::GhError,
    runner,
};
use serde_json::{Value, json};
use std::sync::Mutex;

fn fixture(name: &str) -> Value {
    let s = std::fs::read_to_string(format!("tests/fixtures/{name}")).unwrap();
    serde_json::from_str(&s).unwrap()
}

/// One recorded call: the query and its variables.
type Call = (String, Vec<(String, String)>);

/// Serves pages keyed by (search string, cursor) and records every call.
struct Scripted {
    pages: Vec<(String, Option<String>, Result<Value, GhError>)>,
    calls: Mutex<Vec<Call>>,
}

impl Scripted {
    fn new(pages: Vec<(&str, Option<&str>, Result<Value, GhError>)>) -> Self {
        Scripted {
            pages: pages
                .into_iter()
                .map(|(q, a, v)| (q.to_string(), a.map(String::from), v))
                .collect(),
            calls: Mutex::new(Vec::new()),
        }
    }
    fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }
}

fn unused<T>() -> Result<T, GhError> {
    Err(GhError::Parse("not used".into()))
}

impl GhClient for Scripted {
    async fn auth_status(&self) -> Result<String, GhError> {
        unused()
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        unused()
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        unused()
    }
    async fn my_teams(&self, _: u32) -> Result<Value, GhError> {
        unused()
    }
    async fn graphql(&self, query: &str, vars: &[(&str, &str)]) -> Result<Value, GhError> {
        let owned: Vec<(String, String)> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        self.calls.lock().unwrap().push((query.to_string(), owned));
        let get = |k: &str| vars.iter().find(|(n, _)| *n == k).map(|(_, v)| *v);
        let (q, after) = (get("q").unwrap_or(""), get("after"));
        self.pages
            .iter()
            .find(|(pq, pa, _)| pq == q && pa.as_deref() == after)
            .map(|(_, _, r)| r.clone())
            .unwrap_or_else(|| Err(GhError::Parse(format!("unscripted {q} {after:?}"))))
    }
}

const INV: &str = "is:pr is:open org:example-org involves:@me";
const REV: &str = "is:pr is:open org:example-org review-requested:@me";
const AUT: &str = "is:pr is:open org:example-org author:@me";

fn recorded_org() -> Scripted {
    Scripted::new(vec![
        (INV, None, Ok(fixture("search_involves_1.json"))),
        (
            INV,
            Some("Y3Vyc29yOjI="),
            Ok(fixture("search_involves_2.json")),
        ),
        (REV, None, Ok(fixture("search_review_requested.json"))),
        (AUT, None, Ok(fixture("search_author.json"))),
    ])
}

// --- S6 clause 1: per-org query building and cursor pagination ---

#[test]
fn three_kinds_build_three_search_strings() {
    let got: Vec<String> = SearchKind::ALL
        .iter()
        .map(|k| search_string("example-org", *k).unwrap())
        .collect();
    assert_eq!(got, [INV, REV, AUT]);
}

#[test]
fn every_built_page_passes_the_allow_list_and_is_pinned() {
    for kind in SearchKind::ALL {
        for after in [None, Some("Y3Vyc29yOjI=")] {
            let vars = page_vars("example-org", kind, after).unwrap();
            let refs: Vec<(&str, &str)> =
                vars.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            let args = graphql_args(SEARCH_QUERY, &refs);
            allowlist::check(&args).expect("discovery page must be allow-listed");
            let cmd = runner::build(&args).expect("builds");
            let built: Vec<String> = cmd
                .as_std()
                .get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            assert_eq!(&built[..4], ["api", "--hostname", "github.com", "graphql"]);
            // The query is one arg; vars are exactly q (+ after), nothing else.
            assert_eq!(built[5], format!("query={SEARCH_QUERY}"));
            let mut want = vec![
                "-F".to_string(),
                format!("q={}", search_string("example-org", kind).unwrap()),
            ];
            if let Some(c) = after {
                want.extend(["-F".to_string(), format!("after={c}")]);
            }
            assert_eq!(built[6..], want[..]);
        }
    }
}

#[test]
fn template_is_a_read_only_paginated_query() {
    let t = SEARCH_QUERY.to_ascii_lowercase();
    assert!(t.starts_with("query("));
    assert!(!t.contains("mutation"));
    assert!(t.contains("after: $after") && t.contains("endcursor"));
    assert!(t.contains("hasnextpage"));
    assert!(SEARCH_QUERY.contains("... on Team { slug organization { login } }"));
    assert!(SEARCH_QUERY.contains("labels(first: 50)"));
    // The branches a PR comes from and goes to are part of what discovery reads.
    assert!(SEARCH_QUERY.contains("headRefName baseRefName"));
}

#[test]
fn hostile_org_names_are_refused_before_building() {
    let bad = [
        "",
        "example-org involves:@me",
        "a repo:x/y",
        "org:evil",
        "-x",
        "x-",
        "a--b",
        "@m.graphql",
        "a\"b",
        "a\nb",
        "a;b",
        "ünicode",
        &"a".repeat(40),
    ];
    for org in bad {
        for kind in SearchKind::ALL {
            assert!(
                matches!(search_string(org, kind), Err(GhError::Forbidden(_))),
                "{org:?}"
            );
            assert!(page_vars(org, kind, None).is_err(), "{org:?}");
        }
    }
    assert!(search_string("a", SearchKind::Author).is_ok());
    assert!(search_string(&"a".repeat(39), SearchKind::Author).is_ok());
    assert!(search_string("Example-Org-2", SearchKind::Author).is_ok());
}

fn refused(c: &str) -> bool {
    matches!(
        page_vars("example-org", SearchKind::Involves, Some(c)),
        Err(GhError::Parse(_))
    )
}

fn page_with_cursor(c: &str) -> Value {
    let mut v = fixture("search_involves_1.json");
    v["data"]["search"]["pageInfo"]["endCursor"] = json!(c);
    v
}

/// Cursors gh `-F` would turn into numbers, files or other non-strings, or
/// that fall outside base64 entirely.
const HOSTILE_CURSORS: &[&str] = &[
    "-5",
    "+5",
    "-0",
    "+0",
    "-",
    "+",
    "-Y3Vyc29yOjI=",
    "+Y3Vyc29yOjI=",
    "/Y3Vy",
    "=",
    "==",
    "Y3Vy===",
    "Y3=Vy",
    "",
    " ",
    "Y3Vy ",
    " Y3Vy",
    "Y3\tVy",
    "a b",
    "a\nb",
    "a\r",
    "@/etc/passwd",
    "@m.graphql",
    "Y3Vy@",
    "null",
    "true",
    "false",
    "12345",
    "0",
    "a;b",
    "a&b",
    "%41",
    "a:b",
    "Y3Vyc29yOjI=\0",
    "ü",
];

// --- S6 clause 1 (#22): signed or non-base64 cursors are refused before any gh call ---

#[test]
fn signed_and_non_base64_cursors_are_refused() {
    for c in HOSTILE_CURSORS {
        assert!(refused(c), "{c:?} must be refused");
    }
}

#[test]
fn over_long_cursor_is_refused_at_the_bound() {
    let at = format!("Y{}", "a".repeat(CURSOR_MAX_LEN - 1));
    assert!(!refused(&at), "a cursor of exactly CURSOR_MAX_LEN is fine");
    assert!(
        refused(&format!("{at}a")),
        "one past CURSOR_MAX_LEN is refused"
    );
}

#[test]
fn hostile_end_cursor_is_refused_by_the_page_parser() {
    for c in HOSTILE_CURSORS {
        assert!(
            matches!(parse_page(&page_with_cursor(c)), Err(GhError::Parse(_))),
            "{c:?}"
        );
    }
}

#[tokio::test]
async fn hostile_end_cursor_never_reaches_a_second_gh_call() {
    for c in ["-5", "+5", "-0", "-Y3Vy", "@/etc/passwd", " Y3Vy", ""] {
        let s = Scripted::new(vec![(INV, None, Ok(page_with_cursor(c)))]);
        assert!(
            matches!(
                search_all(&s, "example-org", SearchKind::Involves).await,
                Err(GhError::Parse(_))
            ),
            "{c:?}"
        );
        assert_eq!(s.calls().len(), 1, "{c:?} must not be sent to gh");
    }
}

// --- S6 clause 2 (#22): real recorded base64 cursors are still accepted ---

#[test]
fn recorded_fixture_cursors_are_accepted() {
    let mut seen = 0;
    for f in [
        "search_involves_1.json",
        "search_involves_2.json",
        "search_review_requested.json",
        "search_author.json",
    ] {
        if let Some(c) = fixture(f)["data"]["search"]["pageInfo"]["endCursor"].as_str() {
            assert!(cursor_ok(c), "{f}: {c:?}");
            assert_eq!(
                page_vars("example-org", SearchKind::Involves, Some(c)).unwrap()[1],
                ("after".to_string(), c.to_string())
            );
            seen += 1;
        }
    }
    assert_eq!(seen, 3, "three fixtures carry a recorded cursor");
    // Unpadded, one-pad and two-pad base64 shapes all pass.
    for c in [
        "Y3Vyc29yOjEw",
        "Y3Vyc29yOjI=",
        "Y3Vyc29yOg==",
        "c0",
        "a+/9",
        "Y3Vyc29yOnYyOpK-YXBp_w==",
        "Zz",
    ] {
        assert!(cursor_ok(c), "{c:?}");
    }
}

// --- S6 clause 3 (#22): the guard is an allow-list of the base64 alphabet ---

#[test]
fn alphabet_is_pinned_to_both_base64_spellings() {
    assert_eq!(
        CURSOR_ALPHABET,
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/-_"
    );
    assert_eq!(CURSOR_PAD, b'=');
    assert_eq!(CURSOR_MAX_LEN, 512);
}

#[test]
fn every_byte_is_accepted_iff_it_is_in_the_alphabet() {
    // Sweep all 256 bytes in the body of an otherwise valid cursor: the guard
    // accepts exactly the 66 alphabet bytes, nothing a block-list would miss.
    for b in 0u8..=255 {
        let c = String::from_utf8_lossy(&[b'Y', b, b'Y', b'=']).into_owned();
        assert_eq!(
            cursor_ok(&c),
            CURSOR_ALPHABET.contains(&b),
            "byte {b:#04x} in {c:?}"
        );
    }
}

#[tokio::test]
async fn discovery_runs_three_queries_and_follows_cursors() {
    let c = recorded_org();
    let d = discover_org(&c, "example-org").await.unwrap();
    let calls = c.calls();
    assert!(calls.iter().all(|(q, _)| q == SEARCH_QUERY));
    let vars: Vec<Vec<(String, String)>> = calls.into_iter().map(|(_, v)| v).collect();
    let p = |q: &str| ("q".to_string(), q.to_string());
    let a = |c: &str| ("after".to_string(), c.to_string());
    assert_eq!(
        vars,
        vec![
            vec![p(INV)],
            vec![p(INV), a("Y3Vyc29yOjI=")],
            vec![p(REV)],
            vec![p(AUT)],
        ]
    );
    let nums = |v: &[DiscoveredPr]| v.iter().map(|p| p.number).collect::<Vec<_>>();
    assert_eq!(nums(&d.involves), [12, 7, 3]);
    assert_eq!(nums(&d.review_requested), [12]);
    assert!(d.author.is_empty());
}

// --- S6 clause 2: recorded pages parse into typed PRs ---

#[test]
fn parses_recorded_page_into_typed_prs() {
    let page = parse_page(&fixture("search_involves_1.json")).unwrap();
    assert_eq!(page.next.as_deref(), Some("Y3Vyc29yOjI="));
    assert_eq!(page.prs.len(), 2);
    let pr = &page.prs[0];
    assert_eq!(
        *pr,
        DiscoveredPr {
            node_id: "PR_kwDOJx2mQs6Fh3Ka".into(),
            repo_node_id: "R_kgDOJx2mQs".into(),
            repo_owner: "example-org".into(),
            repo_name: "widgets".into(),
            repo_archived: false,
            default_branch: None,
            number: 12,
            title: "Add retry to sync".into(),
            url: "https://github.com/example-org/widgets/pull/12".into(),
            state: PrState::Open,
            is_draft: false,
            head_ref: Some("retry-sync".into()),
            base_ref: Some("main".into()),
            head_sha: Some("abc0000000000000000000000000000000000001".into()),
            review_decision: Some("CHANGES_REQUESTED".into()),
            mergeable: None,
            merge_state_status: Some("BEHIND".into()),
            ci_state: Some("PENDING".into()),
            additions: Some(12),
            deletions: Some(3),
            author: Some("octocat".into()),
            created_at: "2026-11-01T09:00:00Z".into(),
            updated_at: "2026-11-10T12:00:00Z".into(),
            labels: vec![
                Label {
                    name: "bug".into(),
                    color: "d73a4a".into()
                },
                Label {
                    name: "needs-review".into(),
                    color: "0e8a16".into()
                },
            ],
            review_requests: vec![
                Reviewer::Team {
                    org: "example-org".into(),
                    slug: "core".into()
                },
                Reviewer::User {
                    login: "hubot".into()
                },
            ],
        }
    );
    // Ghost author, draft, deleted reviewer dropped, no labels.
    let pr = &page.prs[1];
    assert_eq!(pr.author, None);
    assert!(pr.is_draft);
    assert!(pr.labels.is_empty());
    assert!(pr.review_requests.is_empty());
}

#[test]
fn repository_facts_and_a_bot_author_are_read() {
    let mut v = fixture("search_involves_1.json");
    let pr = &mut v["data"]["search"]["nodes"][0];
    pr["author"] = serde_json::json!({"__typename": "Bot", "login": "dependabot"});
    pr["repository"]["isArchived"] = true.into();
    pr["repository"]["defaultBranchRef"] = serde_json::json!({"name": "trunk"});
    let page = parse_page(&v).unwrap();
    assert_eq!(page.prs[0].author.as_deref(), Some("dependabot[bot]"));
    assert!(page.prs[0].repo_archived);
    assert_eq!(page.prs[0].default_branch.as_deref(), Some("trunk"));
}

#[test]
fn last_page_has_no_next_and_maps_bots_and_teams() {
    let page = parse_page(&fixture("search_involves_2.json")).unwrap();
    assert_eq!(page.next, None);
    assert_eq!(
        page.prs[0].review_requests,
        [
            Reviewer::User {
                login: "review-bot[bot]".into()
            },
            Reviewer::Team {
                org: "example-org".into(),
                slug: "docs".into()
            },
        ]
    );
    let empty = parse_page(&fixture("search_author.json")).unwrap();
    assert!(empty.prs.is_empty() && empty.next.is_none());
}

#[test]
fn merged_and_closed_states_parse() {
    for (s, want) in [("MERGED", PrState::Merged), ("CLOSED", PrState::Closed)] {
        let mut v = fixture("search_involves_2.json");
        v["data"]["search"]["nodes"][0]["state"] = json!(s);
        assert_eq!(parse_page(&v).unwrap().prs[0].state, want);
    }
}

// --- S6 clause 3: wrong shapes, null nodes, partial pages -> Parse ---

fn mutated(f: impl Fn(&mut Value)) -> Value {
    let mut v = fixture("search_involves_1.json");
    f(&mut v);
    v
}

#[test]
fn wrong_shapes_are_typed_parse_errors() {
    let cases: Vec<(&str, Value)> = vec![
        ("not an object", json!([])),
        ("null", Value::Null),
        ("string", json!("data")),
        ("no data", json!({"errors": []})),
        ("null data", json!({"data": null})),
        ("null search", json!({"data": {"search": null}})),
        ("search is array", json!({"data": {"search": []}})),
        (
            "no pageInfo",
            mutated(|v| {
                v["data"]["search"]
                    .as_object_mut()
                    .unwrap()
                    .remove("pageInfo");
            }),
        ),
        (
            "nodes not array",
            mutated(|v| v["data"]["search"]["nodes"] = json!({})),
        ),
        (
            "nodes null",
            mutated(|v| v["data"]["search"]["nodes"] = Value::Null),
        ),
        (
            "null node",
            mutated(|v| v["data"]["search"]["nodes"][1] = Value::Null),
        ),
        (
            "empty node (an Issue)",
            mutated(|v| v["data"]["search"]["nodes"][0] = json!({})),
        ),
        (
            "number is string",
            mutated(|v| v["data"]["search"]["nodes"][0]["number"] = json!("12")),
        ),
        (
            "negative number",
            mutated(|v| v["data"]["search"]["nodes"][0]["number"] = json!(-1)),
        ),
        (
            "float number",
            mutated(|v| v["data"]["search"]["nodes"][0]["number"] = json!(1.5)),
        ),
        (
            "huge number",
            mutated(|v| v["data"]["search"]["nodes"][0]["number"] = json!(1e30)),
        ),
        (
            "unknown state",
            mutated(|v| v["data"]["search"]["nodes"][0]["state"] = json!("DELETED")),
        ),
        (
            "isDraft string",
            mutated(|v| v["data"]["search"]["nodes"][0]["isDraft"] = json!("no")),
        ),
        (
            "null title",
            mutated(|v| v["data"]["search"]["nodes"][0]["title"] = Value::Null),
        ),
        (
            "null repository",
            mutated(|v| v["data"]["search"]["nodes"][0]["repository"] = Value::Null),
        ),
        (
            "null repo owner",
            mutated(|v| v["data"]["search"]["nodes"][0]["repository"]["owner"] = Value::Null),
        ),
        (
            "author without login",
            mutated(|v| v["data"]["search"]["nodes"][0]["author"] = json!({})),
        ),
        (
            "null label node",
            mutated(|v| v["data"]["search"]["nodes"][0]["labels"]["nodes"][0] = Value::Null),
        ),
        (
            "labels null",
            mutated(|v| v["data"]["search"]["nodes"][0]["labels"] = Value::Null),
        ),
        (
            "label color number",
            mutated(|v| v["data"]["search"]["nodes"][0]["labels"]["nodes"][0]["color"] = json!(7)),
        ),
        (
            "null review request node",
            mutated(|v| {
                v["data"]["search"]["nodes"][0]["reviewRequests"]["nodes"][0] = Value::Null
            }),
        ),
        (
            "reviewer without typename",
            mutated(|v| {
                v["data"]["search"]["nodes"][0]["reviewRequests"]["nodes"][1]["requestedReviewer"] =
                    json!({"login": "hubot"})
            }),
        ),
        (
            "unknown reviewer type",
            mutated(|v| {
                v["data"]["search"]["nodes"][0]["reviewRequests"]["nodes"][1]["requestedReviewer"] =
                    json!({"__typename": "Enterprise", "login": "x"})
            }),
        ),
        (
            "team without org",
            mutated(|v| {
                v["data"]["search"]["nodes"][0]["reviewRequests"]["nodes"][0]["requestedReviewer"] =
                    json!({"__typename": "Team", "slug": "core", "organization": null})
            }),
        ),
        (
            "hasNextPage string",
            mutated(|v| v["data"]["search"]["pageInfo"]["hasNextPage"] = json!("true")),
        ),
        // Partial last page: claims more but gives no cursor to get it.
        (
            "more but null cursor",
            mutated(|v| v["data"]["search"]["pageInfo"]["endCursor"] = Value::Null),
        ),
        (
            "more but empty cursor",
            mutated(|v| v["data"]["search"]["pageInfo"]["endCursor"] = json!("")),
        ),
        (
            "more but hostile cursor",
            mutated(|v| v["data"]["search"]["pageInfo"]["endCursor"] = json!("@/etc/passwd")),
        ),
        (
            "more but null-literal cursor",
            mutated(|v| v["data"]["search"]["pageInfo"]["endCursor"] = json!("null")),
        ),
    ];
    for (name, v) in cases {
        let r = std::panic::catch_unwind(|| parse_page(&v));
        match r {
            Ok(Err(GhError::Parse(_))) => {}
            other => panic!("{name}: expected Parse error, got {other:?}"),
        }
    }
}

#[tokio::test]
async fn truncated_last_page_is_a_parse_error() {
    // A page cut off mid-stream never parses as JSON (client::parse path).
    let s = std::fs::read_to_string("tests/fixtures/search_involves_2.json").unwrap();
    let cut = &s[..s.len() / 2];
    let e = serde_json::from_str::<Value>(cut).map_err(|e| GhError::Parse(e.to_string()));
    assert!(matches!(e, Err(GhError::Parse(_))));
    // And a client that returns that Parse error stops the whole search.
    let c = Scripted::new(vec![
        (INV, None, Ok(fixture("search_involves_1.json"))),
        (INV, Some("Y3Vyc29yOjI="), Err(e.unwrap_err())),
    ]);
    assert!(matches!(
        search_all(&c, "example-org", SearchKind::Involves).await,
        Err(GhError::Parse(_))
    ));
}

#[tokio::test]
async fn null_node_on_a_later_page_fails_the_search() {
    let mut p2 = fixture("search_involves_2.json");
    p2["data"]["search"]["nodes"] = json!([null]);
    let c = Scripted::new(vec![
        (INV, None, Ok(fixture("search_involves_1.json"))),
        (INV, Some("Y3Vyc29yOjI="), Ok(p2)),
    ]);
    assert!(matches!(
        search_all(&c, "example-org", SearchKind::Involves).await,
        Err(GhError::Parse(_))
    ));
}

#[tokio::test]
async fn stuck_cursor_is_an_error_not_a_loop() {
    let mut p2 = fixture("search_involves_1.json");
    p2["data"]["search"]["pageInfo"]["endCursor"] = json!("Y3Vyc29yOjI=");
    let c = Scripted::new(vec![
        (INV, None, Ok(fixture("search_involves_1.json"))),
        (INV, Some("Y3Vyc29yOjI="), Ok(p2)),
    ]);
    assert!(matches!(
        search_all(&c, "example-org", SearchKind::Involves).await,
        Err(GhError::Parse(_))
    ));
    assert_eq!(c.calls().len(), 2);
}

#[tokio::test]
async fn endless_pagination_is_capped() {
    // Every page points at a fresh cursor; the search must stop at MAX_PAGES.
    let mut pages = Vec::new();
    let cursors: Vec<String> = (0..=MAX_PAGES + 1).map(|i| format!("c{i}")).collect();
    for i in 0..=MAX_PAGES {
        let mut v = fixture("search_involves_1.json");
        v["data"]["search"]["pageInfo"]["endCursor"] = json!(cursors[i]);
        let after = if i == 0 {
            None
        } else {
            Some(cursors[i - 1].as_str())
        };
        pages.push((INV, after, Ok(v)));
    }
    let c = Scripted::new(pages);
    assert!(matches!(
        search_all(&c, "example-org", SearchKind::Involves).await,
        Err(GhError::Parse(_))
    ));
    assert_eq!(c.calls().len(), MAX_PAGES);
}

#[tokio::test]
async fn graphql_and_rate_errors_propagate_unchanged() {
    for e in [
        GhError::GraphQl(vec!["x".into()]),
        GhError::RateLimited { reset: 9 },
        GhError::NotAuthenticated,
    ] {
        let c = Scripted::new(vec![(INV, None, Err(e.clone()))]);
        assert_eq!(discover_org(&c, "example-org").await, Err(e));
    }
}

// --- S6 clause 1 (#24): the query requests PR and repo node ids; DiscoveredPr carries them ---

#[test]
fn query_requests_pr_and_repository_node_ids() {
    // `id` is the first PullRequest field and the repository selects its own id.
    assert!(SEARCH_QUERY.contains("... on PullRequest { id number title"));
    assert!(
        SEARCH_QUERY.contains(
            "repository { id name isArchived defaultBranchRef { name } owner { login } }"
        )
    );
    // Still one fixed, read-only, allow-listed template.
    let args = graphql_args(SEARCH_QUERY, &[("q", INV)]);
    allowlist::check(&args).expect("query with ids must stay allow-listed");
}

#[test]
fn discovered_prs_carry_their_pr_and_repo_node_ids() {
    let page = parse_page(&fixture("search_involves_1.json")).unwrap();
    let ids: Vec<(&str, &str)> = page
        .prs
        .iter()
        .map(|p| (p.node_id.as_str(), p.repo_node_id.as_str()))
        .collect();
    assert_eq!(
        ids,
        [
            ("PR_kwDOJx2mQs6Fh3Ka", "R_kgDOJx2mQs"),
            ("PR_kwDOKc9pLw6Ab1Tz", "R_kgDOKc9pLw"),
        ]
    );
    // Ids come from the page, not from a default: change them and they follow.
    let mut v = fixture("search_involves_1.json");
    v["data"]["search"]["nodes"][0]["id"] = json!("PR_kwDOZZZZZZ6Zzzzz");
    v["data"]["search"]["nodes"][0]["repository"]["id"] = json!("R_kgDOZZZZZZ");
    let pr = &parse_page(&v).unwrap().prs[0];
    assert_eq!(pr.node_id, "PR_kwDOZZZZZZ6Zzzzz");
    assert_eq!(pr.repo_node_id, "R_kgDOZZZZZZ");
}

#[tokio::test]
async fn discovery_carries_node_ids_across_pages_and_searches() {
    let d = discover_org(&recorded_org(), "example-org").await.unwrap();
    let ids = |v: &[DiscoveredPr]| {
        v.iter()
            .map(|p| (p.node_id.clone(), p.repo_node_id.clone()))
            .collect::<Vec<_>>()
    };
    let s = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(
        ids(&d.involves),
        [
            s("PR_kwDOJx2mQs6Fh3Ka", "R_kgDOJx2mQs"),
            s("PR_kwDOKc9pLw6Ab1Tz", "R_kgDOKc9pLw"),
            s("PR_kwDOJx2mQs6E0qWm", "R_kgDOJx2mQs"),
        ]
    );
    // The same PR found by two searches has the same node id.
    assert_eq!(
        ids(&d.review_requested),
        [s("PR_kwDOJx2mQs6Fh3Ka", "R_kgDOJx2mQs")]
    );
}

// --- S6 clause 2 (#24): a missing, empty or non-string PR or repo node id is a typed Parse error ---

#[test]
fn missing_empty_or_non_string_node_ids_are_parse_errors() {
    let bad_ids = [
        ("empty", json!("")),
        ("blank", json!("   ")),
        ("null", Value::Null),
        ("number", json!(42)),
        ("object", json!({"id": "PR_x"})),
        ("bool", json!(true)),
    ];
    for node in [0usize, 1] {
        for (name, bad) in &bad_ids {
            let pr = mutated(|v| v["data"]["search"]["nodes"][node]["id"] = bad.clone());
            assert!(
                matches!(parse_page(&pr), Err(GhError::Parse(_))),
                "PR {node} id {name}"
            );
            let repo =
                mutated(|v| v["data"]["search"]["nodes"][node]["repository"]["id"] = bad.clone());
            assert!(
                matches!(parse_page(&repo), Err(GhError::Parse(_))),
                "repo {node} id {name}"
            );
        }
        let no_pr = mutated(|v| {
            v["data"]["search"]["nodes"][node]
                .as_object_mut()
                .unwrap()
                .remove("id");
        });
        assert!(
            matches!(parse_page(&no_pr), Err(GhError::Parse(_))),
            "PR {node} id missing"
        );
        let no_repo = mutated(|v| {
            v["data"]["search"]["nodes"][node]["repository"]
                .as_object_mut()
                .unwrap()
                .remove("id");
        });
        assert!(
            matches!(parse_page(&no_repo), Err(GhError::Parse(_))),
            "repo {node} id missing"
        );
    }
}

#[tokio::test]
async fn missing_node_id_on_a_later_page_fails_the_search() {
    let mut p2 = fixture("search_involves_2.json");
    p2["data"]["search"]["nodes"][0]["repository"]["id"] = json!("");
    let c = Scripted::new(vec![
        (INV, None, Ok(fixture("search_involves_1.json"))),
        (INV, Some("Y3Vyc29yOjI="), Ok(p2)),
    ]);
    assert!(matches!(
        search_all(&c, "example-org", SearchKind::Involves).await,
        Err(GhError::Parse(_))
    ));
}

// --- S6 clause 3 (#24): recorded fixtures include node ids and still parse ---

#[test]
fn every_recorded_pr_node_has_realistic_node_ids_and_parses() {
    let mut prs = 0;
    for f in [
        "search_involves_1.json",
        "search_involves_2.json",
        "search_review_requested.json",
        "search_author.json",
    ] {
        let raw = fixture(f);
        let parsed = parse_page(&raw).unwrap_or_else(|e| panic!("{f}: {e:?}"));
        let nodes = raw["data"]["search"]["nodes"].as_array().unwrap();
        assert_eq!(nodes.len(), parsed.prs.len(), "{f}");
        for (n, pr) in nodes.iter().zip(&parsed.prs) {
            let id = n["id"].as_str().expect("recorded PR id");
            let rid = n["repository"]["id"].as_str().expect("recorded repo id");
            assert!(id.starts_with("PR_kwDO") && id.len() > 7, "{f}: {id}");
            assert!(rid.starts_with("R_kgDO") && rid.len() > 6, "{f}: {rid}");
            assert_eq!((pr.node_id.as_str(), pr.repo_node_id.as_str()), (id, rid));
            prs += 1;
        }
    }
    assert_eq!(prs, 4, "four recorded PR nodes across the fixtures");
}

#[test]
fn a_prs_branches_are_parsed_and_a_deleted_fork_has_none() {
    let page = parse_page(&fixture("search_involves_1.json")).unwrap();
    assert_eq!(page.prs[0].head_ref.as_deref(), Some("retry-sync"));
    assert_eq!(page.prs[0].base_ref.as_deref(), Some("main"));
    // A null head branch (its fork is gone) parses; the base is still known.
    assert_eq!(page.prs[1].head_ref, None);
    assert_eq!(page.prs[1].base_ref.as_deref(), Some("main"));
}
