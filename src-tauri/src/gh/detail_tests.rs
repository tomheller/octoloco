//! S11 detail fetch: one aliased GraphQL query per bounded batch of PR node
//! ids, the typed parser behind it, and its typed failures.

use super::{
    allowlist,
    client::{self, FixtureGhClient, GhClient},
    detail::*,
    error::GhError,
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    ffi::OsString,
    path::{Path, PathBuf},
    sync::Mutex,
};

/// The two PR ids the recorded batch was fetched for (sanitized).
const ID0: &str = "PR_kwDOmU2wpYVinhS0oONgVZ";
const ID1: &str = "PR_kwDOBsP5anpqVBHUHyzIIp";

fn fixture_text() -> String {
    std::fs::read_to_string("tests/fixtures/detail_batch.json").unwrap()
}

fn fixture() -> Value {
    serde_json::from_str(&fixture_text()).unwrap()
}

/// Counts every `graphql` call; answers with a canned value.
struct Recording {
    calls: Mutex<usize>,
    answer: Value,
}

impl Recording {
    fn new(answer: Value) -> Self {
        Recording {
            calls: Mutex::new(0),
            answer,
        }
    }
    fn calls(&self) -> usize {
        *self.calls.lock().unwrap()
    }
}

impl GhClient for Recording {
    async fn auth_status(&self) -> Result<String, GhError> {
        unreachable!("detail fetch only uses graphql")
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        unreachable!("detail fetch only uses graphql")
    }
    async fn graphql(&self, _q: &str, _v: &[(&str, &str)]) -> Result<Value, GhError> {
        *self.calls.lock().unwrap() += 1;
        Ok(self.answer.clone())
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        unreachable!("detail fetch only uses graphql")
    }
    async fn my_teams(&self, _page: u32) -> Result<Value, GhError> {
        unreachable!("detail fetch only uses graphql")
    }
}

/// A fake `gh` first on an injected PATH: it appends every argv (one arg
/// per line, then `--END--`) to `calls.log` and prints the fixture.
struct FakeGh {
    dir: PathBuf,
}

impl FakeGh {
    fn new(tag: &str, stdout: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "octoloco-fake-gh-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("out.json"), stdout).unwrap();
        let script = format!(
            "#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\" >> '{d}/calls.log'; done\n\
             printf '%s\\n' --END-- >> '{d}/calls.log'\ncat '{d}/out.json'\n",
            d = dir.display()
        );
        let gh = dir.join("gh");
        std::fs::write(&gh, script).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        FakeGh { dir }
    }
    fn env(&self) -> HashMap<OsString, OsString> {
        let path = format!("{}:/usr/bin:/bin", self.dir.display());
        [(OsString::from("PATH"), OsString::from(path))].into()
    }
    /// Every recorded invocation's argv.
    fn calls(&self) -> Vec<Vec<String>> {
        let log = self.dir.join("calls.log");
        if !Path::new(&log).exists() {
            return Vec::new();
        }
        let text = std::fs::read_to_string(log).unwrap();
        let mut out = vec![Vec::new()];
        for l in text.lines() {
            if l == "--END--" {
                out.push(Vec::new());
            } else {
                out.last_mut().unwrap().push(l.to_string());
            }
        }
        out.pop();
        out
    }
}

impl Drop for FakeGh {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The real graphql path (allow-list, pin, env policy, spawn) with only
/// the parent environment injected, so `gh` resolves to the fake.
struct PathClient {
    env: HashMap<OsString, OsString>,
}

impl GhClient for PathClient {
    async fn auth_status(&self) -> Result<String, GhError> {
        unreachable!("detail fetch only uses graphql")
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        unreachable!("detail fetch only uses graphql")
    }
    async fn graphql(&self, q: &str, vars: &[(&str, &str)]) -> Result<Value, GhError> {
        client::real_graphql(q, vars, self.env.clone()).await
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        unreachable!("detail fetch only uses graphql")
    }
    async fn my_teams(&self, _page: u32) -> Result<Value, GhError> {
        unreachable!("detail fetch only uses graphql")
    }
}

/// Small deterministic PRNG (xorshift64*) for the fuzz loops.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

// --- S11 clause 1 (#43): one query fetches a bounded batch of PRs by node id, one alias each, ids as pinned-alphabet variables never spliced in ---

#[test]
fn s11_c1_one_query_has_one_alias_per_pr_for_every_batch_size() {
    for n in 1..=MAX_BATCH {
        let q = batch_query(n).unwrap();
        assert_eq!(q.matches(": node(id: $id").count(), n, "n={n}");
        assert_eq!(q.matches(": ID!").count(), n, "n={n}");
        for i in 0..n {
            assert!(q.contains(&format!("p{i}: node(id: $id{i}) {{ ...PrDetail }}")));
            assert!(q.contains(&format!("$id{i}: ID!")));
        }
        assert!(!q.contains(&format!("p{n}:")), "n={n}");
        assert!(q.starts_with("query("), "read-only query");
        assert!(q.ends_with(DETAIL_FRAGMENT));
    }
}

#[test]
fn s11_c1_batch_is_bounded_empty_and_oversized_are_refused() {
    assert!(matches!(batch_query(0), Err(GhError::Forbidden(_))));
    assert!(matches!(
        batch_query(MAX_BATCH + 1),
        Err(GhError::Forbidden(_))
    ));
    assert!(matches!(batch_request(&[]), Err(GhError::Forbidden(_))));
    let ids: Vec<String> = (0..=MAX_BATCH).map(|i| format!("PR_kwDOx{i}")).collect();
    let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
    assert!(matches!(batch_request(&refs), Err(GhError::Forbidden(_))));
    assert!(batch_request(&refs[..MAX_BATCH]).is_ok());
}

#[test]
fn s11_c1_ids_travel_only_as_variables_never_spliced_into_the_query() {
    let (q, vars) = batch_request(&[ID0, ID1]).unwrap();
    assert_eq!(q, batch_query(2).unwrap());
    assert!(!q.contains(ID0) && !q.contains(ID1));
    assert_eq!(
        vars,
        vec![
            ("id0".to_string(), ID0.to_string()),
            ("id1".to_string(), ID1.to_string())
        ]
    );
    // The exact args gh gets are on the read-only allow-list.
    let refs: Vec<(&str, &str)> = vars.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let args = client::graphql_args(&q, &refs);
    assert!(allowlist::check(&args).is_ok(), "{args:?}");
    assert!(!q.to_ascii_lowercase().contains("mutation"));
}

#[test]
fn s11_c1_node_id_alphabet_table() {
    let ok = [
        ID0,
        ID1,
        "PR_kwDODKw3uc8AAAABP5Gt_g",
        "MDExOlB1bGxSZXF1ZXN0MTIz",
        "MDExOlB1bGx+ZX/1ZXN0MQ==",
        "PR-x",
        "a",
    ];
    for id in ok {
        assert!(node_id_ok(id), "{id}");
    }
    let long = format!("P{}", "a".repeat(NODE_ID_MAX_LEN));
    let bad = [
        "",
        "true",
        "false",
        "null",
        "123",
        "-5",
        "+5",
        "_x",
        "@ids.txt",
        "PR x",
        "PR\nx",
        "PR\"x",
        "PR)x",
        "PR}x",
        "PR$x",
        "PR;x",
        "PR=x",
        "PR===",
        "=",
        "PR\u{e9}",
        "PR%5F",
        long.as_str(),
    ];
    for id in bad {
        assert!(!node_id_ok(id), "{id:?}");
    }
}

#[test]
fn s11_c1_node_id_fuzz_accepts_only_the_pinned_alphabet() {
    let mut r = Rng(0x43_43_43_43);
    let pool: Vec<char> = (0u8..128)
        .map(char::from)
        .chain(['\u{e9}', '\u{200b}'])
        .collect();
    for _ in 0..20_000 {
        let len = r.below(12);
        let s: String = (0..len).map(|_| pool[r.below(pool.len())]).collect();
        if node_id_ok(&s) {
            let b = s.as_bytes();
            assert!(b[0].is_ascii_alphabetic(), "{s:?}");
            let body = s.trim_end_matches('=');
            assert!(s.len() - body.len() <= 2, "{s:?}");
            assert!(
                body.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_-+/".contains(&c)),
                "{s:?}"
            );
        }
    }
}

#[tokio::test]
async fn s11_c1_refused_batches_make_no_graphql_call() {
    let dup = [ID0, ID0];
    let many: Vec<String> = (0..=MAX_BATCH).map(|i| format!("PR_{i}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let cases: Vec<&[&str]> = vec![
        &[],
        &dup,
        &many,
        &[ID0, "PR_x) { viewer { login } } #"],
        &["@/etc/passwd"],
        &["true"],
        &["-F"],
    ];
    for ids in cases {
        let c = Recording::new(fixture());
        let got = fetch_batch(&c, ids).await;
        assert!(matches!(got, Err(GhError::Forbidden(_))), "{ids:?}");
        assert_eq!(c.calls(), 0, "{ids:?}");
    }
}

#[tokio::test]
async fn s11_c1_fake_gh_on_path_gets_one_call_with_ids_as_variables() {
    let fake = FakeGh::new("one-call", &fixture_text());
    let c = PathClient { env: fake.env() };
    let got = fetch_batch(&c, &[ID0, ID1]).await.unwrap();
    assert_eq!(got.len(), 2);
    let calls = fake.calls();
    assert_eq!(calls.len(), 1, "one gh call per batch: {calls:?}");
    let want: Vec<String> = [
        "api",
        "--hostname",
        "github.com",
        "graphql",
        "-f",
        &format!("query={}", batch_query(2).unwrap()),
        "-F",
        &format!("id0={ID0}"),
        "-F",
        &format!("id1={ID1}"),
    ]
    .map(String::from)
    .to_vec();
    assert_eq!(calls[0], want);
}

#[tokio::test]
async fn s11_c1_fake_gh_on_path_is_never_started_for_a_refused_batch() {
    let fake = FakeGh::new("refused", &fixture_text());
    let c = PathClient { env: fake.env() };
    for ids in [&[][..], &[ID0, ID0][..], &["PR_x y"][..], &["null"][..]] {
        assert!(matches!(
            fetch_batch(&c, ids).await,
            Err(GhError::Forbidden(_))
        ));
    }
    assert!(fake.calls().is_empty(), "{:?}", fake.calls());
    // Sanity: the same fake does get called for a valid batch.
    fetch_batch(&c, &[ID0, ID1]).await.unwrap();
    assert_eq!(fake.calls().len(), 1);
}

// --- S11 clause 2 (#43): recorded fixtures parse into typed reviews, threads with comments, PR comments, check runs, timeline events and head sha ---

#[test]
fn s11_c2_recorded_batch_parses_into_typed_detail() {
    let v = fixture();
    let got = parse_batch(&[ID0, ID1], &v).unwrap();
    assert_eq!(got.len(), 2);
    let p = &got[0];
    assert_eq!(p.node_id, ID0);
    assert_eq!(p.number, 15083);
    assert_eq!(p.head_sha, v["data"]["p0"]["headRefOid"].as_str().unwrap());
    assert_eq!(p.head_sha.len(), 40);
    assert_eq!(p.updated_at, "2026-11-17T19:18:46Z");

    // Reviews: a bot and a user, typed states, reviewed commit.
    assert_eq!(p.reviews.len(), 2);
    assert_eq!(p.reviews[0].state, ReviewState::Commented);
    assert_eq!(
        p.reviews[0].author,
        Some(Actor {
            login: "example-review-bot".into(),
            is_bot: true
        })
    );
    assert_eq!(p.reviews[1].state, ReviewState::Approved);
    assert_eq!(
        p.reviews[1].author,
        Some(Actor {
            login: "octocat".into(),
            is_bot: false
        })
    );
    assert_eq!(
        p.reviews[1].commit_sha.as_deref(),
        Some(p.head_sha.as_str())
    );
    assert!(p.reviews.iter().all(|r| r.submitted_at.is_some()));

    // Threads with their comments.
    assert_eq!(p.threads.len(), 5);
    let t = &p.threads[0];
    assert_eq!(t.path, "src/example_1.ts");
    assert_eq!(t.line, Some(35));
    assert!(!t.is_resolved && !t.is_outdated);
    assert_eq!(t.comments.len(), 1);
    assert!(t.comments[0].id.starts_with("PRRC_"));
    assert!(t.comments[0].url.contains("#discussion_r"));
    assert!(p.threads.iter().all(|t| t.id.starts_with("PRRT_")));

    // PR-level comments.
    assert_eq!(p.comments.len(), 1);
    assert!(p.comments[0].id.starts_with("IC_"));

    // Check runs on the head commit.
    assert_eq!(p.check_runs.len(), 18);
    let lint = p.check_runs.iter().find(|c| c.name == "lint").unwrap();
    assert_eq!(lint.status, "COMPLETED");
    assert_eq!(lint.conclusion.as_deref(), Some("SUCCESS"));
    assert!(lint.details_url.is_some() && lint.completed_at.is_some());

    // Timeline events, typed, with actors and commit shas.
    let kinds = |k: EventKind| p.events.iter().filter(|e| e.kind == k).count();
    assert_eq!(kinds(EventKind::CommitPushed), 15);
    assert_eq!(kinds(EventKind::ReviewRequested), 5);
    assert_eq!(kinds(EventKind::Merged), 1);
    assert_eq!(kinds(EventKind::Closed), 1);
    assert_eq!(p.events.len(), 22);
    let merged = p
        .events
        .iter()
        .find(|e| e.kind == EventKind::Merged)
        .unwrap();
    assert!(merged.head_sha.is_some());
    assert!(
        p.events
            .iter()
            .filter(|e| e.kind == EventKind::CommitPushed)
            .all(|e| e.head_sha.as_ref().is_some_and(|s| s.len() == 40))
    );

    // Second PR: bot-authored, bot actors carry is_bot.
    let q = &got[1];
    assert_eq!(q.node_id, ID1);
    assert_eq!(q.number, 15084);
    assert!(q.threads.is_empty());
    assert_eq!(q.check_runs.len(), 28);
    assert!(
        q.events
            .iter()
            .filter_map(|e| e.actor.as_ref())
            .any(|a| a.is_bot)
    );
}

#[tokio::test]
async fn s11_c2_fixture_client_serves_the_recorded_batch() {
    let c = FixtureGhClient {
        files: [("graphql".to_string(), fixture_text())].into(),
    };
    let got = fetch_batch(&c, &[ID0, ID1]).await.unwrap();
    assert_eq!(
        got.iter().map(|p| p.number).collect::<Vec<_>>(),
        [15083, 15084]
    );
}

/// A minimal valid PR node, for shapes the recording does not contain.
pub(super) fn minimal_pr(id: &str) -> Value {
    json!({
        "id": id, "number": 7, "updatedAt": "2026-01-01T00:00:00Z",
        "headRefOid": "abc",
        "reviews": {"nodes": []},
        "reviewThreads": {"nodes": []},
        "comments": {"nodes": []},
        "files": {"totalCount": 0, "nodes": []},
        "commits": {"nodes": []},
        "timelineItems": {"nodes": []}
    })
}

#[test]
fn s11_c2_every_event_kind_and_status_contexts_parse() {
    let mut pr = minimal_pr(ID0);
    let actor = json!({"__typename": "Bot", "login": "ci-bot"});
    pr["timelineItems"]["nodes"] = json!([
        {"__typename": "HeadRefForcePushedEvent", "id": "HRFPE_a", "createdAt": "t1",
         "actor": actor, "afterCommit": {"oid": "f00"}},
        {"__typename": "ReadyForReviewEvent", "id": "RFRE_a", "createdAt": "t2", "actor": null},
        {"__typename": "ReopenedEvent", "id": "REE_a", "createdAt": "t3",
         "actor": {"__typename": "User", "login": "octocat"}},
        {"__typename": "PullRequestCommit", "id": "PURC_a",
         "commit": {"oid": "c0", "committedDate": "t0", "author": {"user": null}}}
    ]);
    pr["commits"]["nodes"] = json!([{"commit": {"oid": "abc", "statusCheckRollup": {
    "contexts": {"nodes": [
        {"__typename": "StatusContext"},
        {"__typename": "CheckRun", "id": "CR_a", "name": "x", "status": "IN_PROGRESS",
         "conclusion": null, "detailsUrl": null, "completedAt": null}
    ]}}}}]);
    let got = parse_batch(&[ID0], &json!({"data": {"p0": pr}})).unwrap();
    let e = &got[0].events;
    assert_eq!(e[0].kind, EventKind::ForcePushed);
    assert_eq!(e[0].head_sha.as_deref(), Some("f00"));
    assert_eq!(
        e[0].actor,
        Some(Actor {
            login: "ci-bot".into(),
            is_bot: true
        })
    );
    assert_eq!(e[1].kind, EventKind::ReadyForReview);
    assert_eq!(e[1].actor, None);
    assert_eq!(e[2].kind, EventKind::Reopened);
    assert_eq!(e[3].kind, EventKind::CommitPushed);
    assert_eq!(e[3].actor, None);
    assert_eq!(
        got[0].check_runs.len(),
        1,
        "status contexts are not check runs"
    );
    assert_eq!(got[0].check_runs[0].conclusion, None);

    // No commits or a null rollup: no check runs, not an error.
    let mut pr = minimal_pr(ID0);
    pr["commits"]["nodes"] = json!([{"commit": {"oid": "abc", "statusCheckRollup": null}}]);
    let got = parse_batch(&[ID0], &json!({"data": {"p0": pr}})).unwrap();
    assert!(got[0].check_runs.is_empty());
}

// --- S11 clause 3 (#43): wrong shapes, null nodes and a PR missing from the response give typed errors, never a panic ---

fn is_parse(r: &Result<Vec<PrDetail>, GhError>) -> bool {
    matches!(r, Err(GhError::Parse(_)))
}

#[test]
fn s11_c3_missing_null_or_mismatched_pr_is_a_typed_error() {
    let v = fixture();
    // A PR missing from the response.
    let mut missing = v.clone();
    missing["data"].as_object_mut().unwrap().remove("p1");
    assert!(is_parse(&parse_batch(&[ID0, ID1], &missing)));
    // A null node (deleted or inaccessible PR).
    let mut null = v.clone();
    null["data"]["p0"] = Value::Null;
    assert!(is_parse(&parse_batch(&[ID0, ID1], &null)));
    // The alias holds a different PR than was asked for.
    assert!(is_parse(&parse_batch(&[ID1, ID0], &v)));
    // An alias nobody asked for.
    assert!(is_parse(&parse_batch(&[ID0], &v)));
    // A node that is not a PullRequest (the fragment selects nothing).
    assert!(is_parse(&parse_batch(&[ID0], &json!({"data": {"p0": {}}}))));
    // No data at all, or data of the wrong type.
    for bad in [
        json!({}),
        json!(null),
        json!([]),
        json!({"data": null}),
        json!({"data": []}),
        json!({"data": "x"}),
    ] {
        assert!(is_parse(&parse_batch(&[ID0], &bad)), "{bad}");
    }
    // GraphQL errors are their own typed variant.
    let errs = json!({"data": {"p0": null}, "errors": [{"message": "Could not resolve"}]});
    assert!(matches!(
        parse_batch(&[ID0], &errs),
        Err(GhError::GraphQl(m)) if m.len() == 1
    ));
}

#[test]
fn s11_c3_null_entries_and_wrong_types_inside_a_pr_are_parse_errors() {
    let cases: Vec<(&str, Value)> = vec![
        ("/reviews/nodes", json!([null])),
        ("/reviewThreads/nodes", json!([null])),
        ("/comments/nodes", json!([null])),
        ("/timelineItems/nodes", json!([null])),
        ("/commits/nodes", json!([null])),
        ("/reviews", json!(null)),
        ("/reviews/nodes", json!({})),
        ("/number", json!("seven")),
        ("/number", json!(-1)),
        ("/headRefOid", json!(null)),
        ("/id", json!("")),
        ("/id", json!(5)),
        (
            "/reviews/nodes",
            json!([{"id": "R", "state": "LGTM", "submittedAt": null, "author": null, "commit": null}]),
        ),
        (
            "/timelineItems/nodes",
            json!([{"__typename": "LabeledEvent", "id": "L", "createdAt": "t", "actor": null}]),
        ),
        ("/timelineItems/nodes", json!([{"id": "X"}])),
        (
            "/reviewThreads/nodes",
            json!([{"id": "T", "path": "a", "line": "x", "isResolved": false,
                    "isOutdated": false, "comments": {"nodes": []}}]),
        ),
        (
            "/commits/nodes",
            json!([{"commit": {"oid": "a", "statusCheckRollup": {"contexts": {"nodes": [
                {"__typename": "CheckRun", "id": "C"}]}}}}]),
        ),
    ];
    for (ptr, val) in cases {
        let mut pr = minimal_pr(ID0);
        *pr.pointer_mut(ptr).unwrap() = val.clone();
        let got = parse_batch(&[ID0], &json!({"data": {"p0": pr}}));
        assert!(is_parse(&got), "{ptr} = {val}: {got:?}");
    }
}

/// Replace, drop or retype one random node of the recorded response.
fn mutate(v: &mut Value, r: &mut Rng) {
    // Walk down a random path, as a JSON pointer.
    let mut ptr = String::new();
    let mut parent = String::new();
    let mut key: Option<String> = None;
    for _ in 0..(1 + r.below(12)) {
        let step = match v.pointer(&ptr).unwrap() {
            Value::Object(m) if !m.is_empty() => {
                let k = m.keys().nth(r.below(m.len())).unwrap().clone();
                key = Some(k.clone());
                k.replace('~', "~0").replace('/', "~1")
            }
            Value::Array(a) if !a.is_empty() => {
                key = None;
                r.below(a.len()).to_string()
            }
            _ => break,
        };
        parent = ptr.clone();
        ptr = format!("{ptr}/{step}");
    }
    // Sometimes drop an object key instead of replacing its value.
    if let (Some(k), 0) = (&key, r.below(4))
        && let Some(Value::Object(m)) = v.pointer_mut(&parent)
    {
        m.remove(k);
        return;
    }
    let new = match r.below(7) {
        0 => Value::Null,
        1 => json!(r.next() as i64),
        2 => json!("PR_kwDOfuzz"),
        3 => json!([]),
        4 => json!({}),
        5 => json!(true),
        _ => json!([null, 1, "x"]),
    };
    *v.pointer_mut(&ptr).unwrap() = new;
}

#[test]
fn s11_c3_fuzzed_recordings_never_panic_and_fail_typed() {
    let base = fixture();
    let mut r = Rng(0x5eed_0043);
    let (mut ok, mut err) = (0, 0);
    for _ in 0..3000 {
        let mut v = base.clone();
        for _ in 0..(1 + r.below(3)) {
            mutate(&mut v, &mut r);
        }
        let got = std::panic::catch_unwind(|| parse_batch(&[ID0, ID1], &v))
            .unwrap_or_else(|_| panic!("parser panicked on {v}"));
        match got {
            Ok(_) => ok += 1,
            Err(GhError::Parse(_)) | Err(GhError::GraphQl(_)) => err += 1,
            Err(e) => panic!("untyped failure {e:?}"),
        }
    }
    assert!(err > 1000, "fuzz must hit errors: ok={ok} err={err}");
}

#[test]
fn s11_c3_truncated_or_garbage_gh_output_is_a_parse_error() {
    let text = fixture_text();
    let mut r = Rng(7);
    for _ in 0..300 {
        // Strictly inside the JSON value (a cut in trailing whitespace is valid).
        let cut = r.below(text.trim_end().len());
        if !text.is_char_boundary(cut) {
            continue;
        }
        let res = std::panic::catch_unwind(|| {
            serde_json::from_str::<Value>(&text[..cut])
                .map_err(|e| GhError::Parse(e.to_string()))
                .and_then(|v| parse_batch(&[ID0, ID1], &v))
        });
        assert!(matches!(res, Ok(Err(GhError::Parse(_)))), "cut at {cut}");
    }
}

#[tokio::test]
async fn s11_c3_fake_gh_returning_a_null_node_is_a_typed_error() {
    let mut v = fixture();
    v["data"]["p1"] = Value::Null;
    let fake = FakeGh::new("null-node", &v.to_string());
    let c = PathClient { env: fake.env() };
    let got = fetch_batch(&c, &[ID0, ID1]).await;
    assert!(matches!(got, Err(GhError::Parse(_))), "{got:?}");
    assert_eq!(fake.calls().len(), 1);
}
