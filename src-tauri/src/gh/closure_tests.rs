//! Closure state by node id (#60): per-id OPEN/CLOSED/MERGED or NotFound,
//! a null node never failing its batch-mates, the bounded read-only batch
//! and its gh argument array, and typed failures under fuzzing.

use super::{
    allowlist,
    client::{self, FixtureGhClient, GhClient},
    closure::*,
    detail::MAX_BATCH,
    error::GhError,
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    ffi::OsString,
    path::{Path, PathBuf},
    sync::Mutex,
};

/// The four ids the hand-written batch answers (fake placeholders):
/// OPEN, MERGED, CLOSED, and one that resolves to null.
const OPEN: &str = "PR_kwDOExAmPl4AAAAB0pEn01";
const MERGED: &str = "PR_kwDOExAmPl4AAAAB0mErg2";
const CLOSED: &str = "PR_kwDOExAmPl4AAAAB0cLsd3";
const GONE: &str = "PR_kwDOExAmPl4AAAAB0dEad4";
const IDS: [&str; 4] = [OPEN, MERGED, CLOSED, GONE];

/// A fake token and a dead proxy: if anything ever escaped to the network
/// it would fail, never reach GitHub.
const FAKE_TOKEN: &str = "FAKE_TOKEN_NOT_REAL_0000";
const DEAD_PROXY: &str = "http://127.0.0.1:9";

fn fixture_text() -> String {
    std::fs::read_to_string("tests/fixtures/closure_batch.json").unwrap()
}

fn fixture() -> Value {
    serde_json::from_str(&fixture_text()).unwrap()
}

fn found(state: PrState, merged_at: Option<&str>, closed_at: Option<&str>) -> Closure {
    Closure::Found {
        state,
        merged_at: merged_at.map(String::from),
        closed_at: closed_at.map(String::from),
    }
}

fn outcomes(got: &[NodeClosure]) -> Vec<(&str, &Closure)> {
    got.iter()
        .map(|c| (c.node_id.as_str(), &c.closure))
        .collect()
}

/// Counts `graphql_partial` calls, keeps their variables, answers with a
/// canned value. `graphql` is never used by the closure query.
struct Canned {
    calls: Mutex<Vec<Vec<(String, String)>>>,
    answer: Value,
}

impl Canned {
    fn new(answer: Value) -> Self {
        Canned {
            calls: Mutex::new(Vec::new()),
            answer,
        }
    }
    fn calls(&self) -> Vec<Vec<(String, String)>> {
        self.calls.lock().unwrap().clone()
    }
}

impl GhClient for Canned {
    async fn auth_status(&self) -> Result<String, GhError> {
        unreachable!("closure fetch only uses graphql_partial")
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        unreachable!("closure fetch only uses graphql_partial")
    }
    async fn graphql(&self, _q: &str, _v: &[(&str, &str)]) -> Result<Value, GhError> {
        unreachable!("closure fetch only uses graphql_partial")
    }
    async fn graphql_partial(&self, _q: &str, v: &[(&str, &str)]) -> Result<Value, GhError> {
        let vars = v
            .iter()
            .map(|(k, x)| (k.to_string(), x.to_string()))
            .collect();
        self.calls.lock().unwrap().push(vars);
        Ok(self.answer.clone())
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        unreachable!("closure fetch only uses graphql_partial")
    }
    async fn my_teams(&self, _page: u32) -> Result<Value, GhError> {
        unreachable!("closure fetch only uses graphql_partial")
    }
}

/// A fake `gh` first on an injected PATH: it appends every argv (one arg
/// per line, then `--END--`) to `calls.log`, logs the proxy variables it
/// saw to `env.log`, prints `out.json` on stdout and `err.txt` on stderr,
/// and exits with the given code (gh exits 1 on a GraphQL error body).
struct FakeGh {
    dir: PathBuf,
}

impl FakeGh {
    fn new(tag: &str, stdout: &str, stderr: &str, code: i32) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "octoloco-fake-gh-closure-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("out.json"), stdout).unwrap();
        std::fs::write(dir.join("err.txt"), stderr).unwrap();
        let script = format!(
            "#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\" >> '{d}/calls.log'; done\n\
             printf '%s\\n' --END-- >> '{d}/calls.log'\n\
             printf '%s\\n' \"${{NO_PROXY-<unset>}}\" \"${{no_proxy-<unset>}}\" \
             \"${{HTTPS_PROXY-<unset>}}\" \"${{GH_TOKEN-<unset>}}\" > '{d}/env.log'\n\
             cat '{d}/out.json'\ncat '{d}/err.txt' >&2\nexit {code}\n",
            d = dir.display()
        );
        let gh = dir.join("gh");
        std::fs::write(&gh, script).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        FakeGh { dir }
    }
    fn ok(tag: &str, stdout: &str) -> Self {
        Self::new(tag, stdout, "", 0)
    }
    /// Fake token, dead proxy, the fake first on PATH; never NO_PROXY.
    fn env(&self) -> HashMap<OsString, OsString> {
        let path = format!("{}:/usr/bin:/bin", self.dir.display());
        let env: HashMap<OsString, OsString> = [
            ("PATH", path.as_str()),
            ("GH_TOKEN", FAKE_TOKEN),
            ("HTTPS_PROXY", DEAD_PROXY),
            ("HTTP_PROXY", DEAD_PROXY),
        ]
        .into_iter()
        .map(|(k, v)| (OsString::from(k), OsString::from(v)))
        .collect();
        assert!(!env.keys().any(|k| k.eq_ignore_ascii_case("NO_PROXY")));
        env
    }
    /// Every logged invocation's argv.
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
    /// NO_PROXY, no_proxy, HTTPS_PROXY, GH_TOKEN as the last child saw them.
    fn child_env(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("env.log"))
            .unwrap()
            .lines()
            .map(String::from)
            .collect()
    }
}

impl Drop for FakeGh {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The real graphql_partial path (allow-list, pin, env policy, spawn, the
/// error-body rule) with only the parent environment injected.
struct PathClient {
    env: HashMap<OsString, OsString>,
}

impl GhClient for PathClient {
    async fn auth_status(&self) -> Result<String, GhError> {
        unreachable!("closure fetch only uses graphql_partial")
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        unreachable!("closure fetch only uses graphql_partial")
    }
    async fn graphql(&self, _q: &str, _v: &[(&str, &str)]) -> Result<Value, GhError> {
        unreachable!("closure fetch only uses graphql_partial")
    }
    async fn graphql_partial(&self, q: &str, vars: &[(&str, &str)]) -> Result<Value, GhError> {
        client::real_graphql_partial(q, vars, self.env.clone()).await
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        unreachable!("closure fetch only uses graphql_partial")
    }
    async fn my_teams(&self, _page: u32) -> Result<Value, GhError> {
        unreachable!("closure fetch only uses graphql_partial")
    }
}

/// The exact argv the fake must log for one batch.
fn expected_argv(ids: &[&str]) -> Vec<String> {
    let mut want: Vec<String> = ["api", "--hostname", "github.com", "graphql", "-f"]
        .map(String::from)
        .to_vec();
    want.push(format!("query={}", closure_query(ids.len()).unwrap()));
    for (i, id) in ids.iter().enumerate() {
        want.push("-F".into());
        want.push(format!("id{i}={id}"));
    }
    want
}

/// A response for `ids` built from per-alias nodes (null = not found).
fn response(nodes: &[Value]) -> Value {
    let data: serde_json::Map<String, Value> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (alias(i), n.clone()))
        .collect();
    json!({ "data": data })
}

fn pr(id: &str, state: &str, merged: bool, merged_at: Value, closed_at: Value) -> Value {
    json!({"__typename": "PullRequest", "id": id, "state": state, "merged": merged,
           "mergedAt": merged_at, "closedAt": closed_at})
}

fn open_pr(id: &str) -> Value {
    pr(id, "OPEN", false, Value::Null, Value::Null)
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

// --- S4 clause 1 (#60): per requested id, OPEN/CLOSED/MERGED with mergedAt and closedAt, or an explicit not-found; a null node for one id never fails the other ids in the batch ---

#[test]
fn s4_c1_hand_written_batch_reads_open_merged_closed_and_not_found() {
    let got = parse_closures(&IDS, &fixture()).unwrap();
    assert_eq!(
        outcomes(&got),
        vec![
            (OPEN, &found(PrState::Open, None, None)),
            (
                MERGED,
                &found(
                    PrState::Merged,
                    Some("2026-11-16T14:02:11Z"),
                    Some("2026-11-16T14:02:11Z")
                )
            ),
            (
                CLOSED,
                &found(PrState::Closed, None, Some("2026-11-12T09:47:30Z"))
            ),
            (GONE, &Closure::NotFound),
        ]
    );
}

#[test]
fn s4_c1_null_node_at_any_position_never_fails_the_others() {
    // Every position in turn (and pairs) is null, with and without the
    // NOT_FOUND error entry GitHub sends; every other id is still read.
    let ids: Vec<String> = (0..MAX_BATCH)
        .map(|i| format!("PR_kwDOExAmPl{i}"))
        .collect();
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    for null_mask in [1u32, 2, 1 << 9, 0b101, 0b11_1111_1111, 0b10_0000_0001] {
        for with_error in [false, true] {
            let nodes: Vec<Value> = ids
                .iter()
                .enumerate()
                .map(|(i, id)| {
                    if null_mask & (1 << i) != 0 {
                        Value::Null
                    } else {
                        open_pr(id)
                    }
                })
                .collect();
            let mut v = response(&nodes);
            if with_error {
                let errs: Vec<Value> = (0..ids.len())
                    .filter(|i| null_mask & (1 << i) != 0)
                    .map(|i| json!({"type": "NOT_FOUND", "path": [alias(i)],
                        "message": format!("Could not resolve to a node with the global id of '{}'.", ids[i])}))
                    .collect();
                v["errors"] = json!(errs);
            }
            let got = parse_closures(&ids, &v)
                .unwrap_or_else(|e| panic!("mask {null_mask:b} err={with_error}: {e:?}"));
            assert_eq!(got.len(), ids.len());
            for (i, c) in got.iter().enumerate() {
                assert_eq!(c.node_id, ids[i]);
                let want = if null_mask & (1 << i) != 0 {
                    Closure::NotFound
                } else {
                    found(PrState::Open, None, None)
                };
                assert_eq!(c.closure, want, "mask {null_mask:b} i={i}");
            }
        }
    }
}

#[test]
fn s4_c1_forbidden_node_reads_as_not_found_for_that_id_only() {
    let mut v = response(&[Value::Null, open_pr(OPEN)]);
    v["errors"] = json!([{"type": "FORBIDDEN", "path": ["c0"],
        "message": "Resource not accessible by integration"}]);
    let got = parse_closures(&[GONE, OPEN], &v).unwrap();
    assert_eq!(got[0].closure, Closure::NotFound);
    assert_eq!(got[1].closure, found(PrState::Open, None, None));
}

#[test]
fn s4_c1_merged_is_never_read_as_closed_and_states_stay_distinct() {
    let got = parse_closures(&IDS, &fixture()).unwrap();
    let states: Vec<Option<PrState>> = got
        .iter()
        .map(|c| match &c.closure {
            Closure::Found { state, .. } => Some(*state),
            _ => None,
        })
        .collect();
    assert_eq!(
        states,
        [
            Some(PrState::Open),
            Some(PrState::Merged),
            Some(PrState::Closed),
            None
        ]
    );
    // Merged carries mergedAt; closed never does.
    let Closure::Found { merged_at, .. } = &got[1].closure else {
        panic!()
    };
    assert!(merged_at.is_some());
    let Closure::Found { merged_at, .. } = &got[2].closure else {
        panic!()
    };
    assert!(merged_at.is_none());
}

#[test]
fn s4_c1_aliases_map_back_to_requested_ids_by_position() {
    // JSON key order is irrelevant: c2 listed first still maps to ids[2].
    let v = json!({"data": {
        "c2": pr(CLOSED, "CLOSED", false, Value::Null, json!("t")),
        "c0": open_pr(OPEN),
        "c1": Value::Null
    }});
    let got = parse_closures(&[OPEN, GONE, CLOSED], &v).unwrap();
    assert_eq!(
        got.iter().map(|c| c.node_id.as_str()).collect::<Vec<_>>(),
        [OPEN, GONE, CLOSED]
    );
    assert_eq!(got[0].closure, found(PrState::Open, None, None));
    assert_eq!(got[1].closure, Closure::NotFound);
    assert_eq!(got[2].closure, found(PrState::Closed, None, Some("t")));
    // Asking in another order than the aliases hold is a typed error.
    assert!(matches!(
        parse_closures(&[MERGED, OPEN, CLOSED, GONE], &fixture()),
        Err(GhError::Parse(_))
    ));
}

#[test]
fn s4_c1_non_pull_request_node_is_a_per_id_outcome() {
    let v = response(&[
        json!({"__typename": "Issue", "id": "I_kwDOExAmPl01"}),
        open_pr(OPEN),
    ]);
    let got = parse_closures(&["I_kwDOExAmPl01", OPEN], &v).unwrap();
    assert_eq!(
        got[0].closure,
        Closure::NotPullRequest {
            typename: "Issue".into()
        }
    );
    assert_eq!(got[1].closure, found(PrState::Open, None, None));
}

#[tokio::test]
async fn s4_c1_fixture_client_serves_the_hand_written_batch() {
    let c = FixtureGhClient {
        files: [("graphql".to_string(), fixture_text())].into(),
    };
    let got = fetch_closures(&c, &IDS).await.unwrap();
    assert_eq!(got.len(), 4);
    assert_eq!(got[3].closure, Closure::NotFound);
}

#[tokio::test]
async fn s4_c1_fake_gh_exiting_nonzero_on_a_null_node_still_returns_the_others() {
    // gh prints the partial body and exits 1 when `errors` is present.
    let fake = FakeGh::new(
        "partial",
        &fixture_text(),
        &format!("gh: Could not resolve to a node with the global id of '{GONE}'.\n"),
        1,
    );
    let c = PathClient { env: fake.env() };
    let got = fetch_closures(&c, &IDS).await.unwrap();
    assert_eq!(got, parse_closures(&IDS, &fixture()).unwrap());
    assert_eq!(got[3].closure, Closure::NotFound);
    assert!(matches!(
        got[1].closure,
        Closure::Found {
            state: PrState::Merged,
            ..
        }
    ));
    assert_eq!(fake.calls(), vec![expected_argv(&IDS)]);
}

// --- S11 clause 2 (#60): ids pass node_id_ok, batches hold at most 10, a fake gh on PATH logs exactly one call per batch with the expected argument array and zero for refused batches ---

#[test]
fn s11_c2_one_read_only_aliased_query_for_every_batch_size() {
    for n in 1..=MAX_BATCH {
        let q = closure_query(n).unwrap();
        assert_eq!(q.matches(": node(id: $id").count(), n, "n={n}");
        assert_eq!(q.matches(": ID!").count(), n, "n={n}");
        assert_eq!(
            q.matches("... on PullRequest { state merged mergedAt closedAt }")
                .count(),
            n
        );
        for i in 0..n {
            assert!(q.contains(&format!("c{i}: node(id: $id{i}) {CLOSURE_SELECTION}")));
        }
        assert!(!q.contains(&format!("c{n}:")), "n={n}");
        assert!(q.starts_with("query("));
        assert!(!q.to_ascii_lowercase().contains("mutation"));
        let ids: Vec<String> = (0..n).map(|i| format!("PR_kwDOq{i}")).collect();
        let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        let (q2, vars) = closure_request(&refs).unwrap();
        assert_eq!(q2, q);
        let vr: Vec<(&str, &str)> = vars.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let args = client::graphql_args(&q, &vr);
        assert!(allowlist::check(&args).is_ok(), "{args:?}");
        for id in &ids {
            assert!(!q.contains(id.as_str()), "ids are variables only");
        }
    }
}

#[test]
fn s11_c2_a_mutation_variant_is_refused_by_the_allow_list() {
    let q = closure_query(1).unwrap();
    for bad in [
        q.replacen("query", "mutation", 1),
        format!("{q} mutation {{ x }}"),
        q.replacen("query", "MUTATION", 1),
    ] {
        let args = client::graphql_args(&bad, &[("id0", OPEN)]);
        assert!(
            matches!(allowlist::check(&args), Err(GhError::Forbidden(_))),
            "{bad}"
        );
    }
}

#[test]
fn s11_c2_batch_is_bounded_to_1_through_10() {
    assert!(matches!(closure_query(0), Err(GhError::Forbidden(_))));
    assert!(matches!(
        closure_query(MAX_BATCH + 1),
        Err(GhError::Forbidden(_))
    ));
    assert_eq!(MAX_BATCH, 10);
    let ids: Vec<String> = (0..=MAX_BATCH).map(|i| format!("PR_kwDOx{i}")).collect();
    let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
    assert!(matches!(closure_request(&refs), Err(GhError::Forbidden(_))));
    assert!(matches!(closure_request(&[]), Err(GhError::Forbidden(_))));
    assert!(closure_request(&refs[..MAX_BATCH]).is_ok());
}

#[tokio::test]
async fn s11_c2_ids_outside_node_id_ok_or_duplicates_are_refused_before_gh() {
    let many: Vec<String> = (0..=MAX_BATCH).map(|i| format!("PR_{i}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let cases: Vec<Vec<&str>> = vec![
        vec![],
        vec![OPEN, OPEN],
        many,
        vec![OPEN, "PR_x) { viewer { login } } #"],
        vec!["@/etc/passwd"],
        vec!["true"],
        vec!["null"],
        vec!["-F"],
        vec!["123"],
        vec![""],
        vec![OPEN, "PR x"],
        vec![OPEN, "PR\nx"],
    ];
    for ids in cases {
        let c = Canned::new(fixture());
        let got = fetch_closures(&c, &ids).await;
        assert!(
            matches!(got, Err(GhError::Forbidden(_))),
            "{ids:?}: {got:?}"
        );
        assert!(c.calls().is_empty(), "{ids:?}");
    }
}

#[tokio::test]
async fn s11_c2_fake_gh_on_path_gets_exactly_one_call_with_the_argument_array() {
    let fake = FakeGh::ok("one-call", &fixture_text());
    let c = PathClient { env: fake.env() };
    let got = fetch_closures(&c, &IDS).await.unwrap();
    assert_eq!(got.len(), 4);
    let calls = fake.calls();
    assert_eq!(calls.len(), 1, "one gh call per batch: {calls:?}");
    assert_eq!(calls[0], expected_argv(&IDS));
    // The child saw the dead proxy and fake token, never a NO_PROXY.
    assert_eq!(
        fake.child_env(),
        ["<unset>", "<unset>", DEAD_PROXY, FAKE_TOKEN]
    );
}

#[tokio::test]
async fn s11_c2_chunked_fetch_makes_one_call_per_batch_of_at_most_10() {
    let ids: Vec<String> = (0..23).map(|i| format!("PR_kwDOchunk{i}")).collect();
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    // The fake answers every call with the 4-id fixture, so batches parse
    // as typed errors; what matters here is the calls it logged.
    let fake = FakeGh::ok("chunks", &fixture_text());
    let c = PathClient { env: fake.env() };
    let res = fetch_closures_chunked(&c, &ids).await;
    assert_eq!(res.len(), 3);
    assert!(
        res.iter()
            .all(|r| matches!(r, Err(GhError::Parse(_)) | Err(GhError::GraphQl(_))))
    );
    let calls = fake.calls();
    assert_eq!(
        calls,
        vec![
            expected_argv(&ids[0..10]),
            expected_argv(&ids[10..20]),
            expected_argv(&ids[20..23]),
        ]
    );
    // And with a client that answers each batch correctly, every id is read.
    let rec = Canned::new(Value::Null);
    let _ = fetch_closures_chunked(&rec, &ids).await;
    let sizes: Vec<usize> = rec.calls().iter().map(Vec::len).collect();
    assert_eq!(sizes, [10, 10, 3]);
}

#[tokio::test]
async fn s11_c2_fake_gh_on_path_is_never_started_for_a_refused_batch() {
    let fake = FakeGh::ok("refused", &fixture_text());
    let c = PathClient { env: fake.env() };
    let eleven: Vec<String> = (0..11).map(|i| format!("PR_kwDOr{i}")).collect();
    let eleven: Vec<&str> = eleven.iter().map(String::as_str).collect();
    for ids in [
        &[][..],
        &[OPEN, OPEN][..],
        &["PR_x y"][..],
        &["null"][..],
        &eleven[..],
    ] {
        assert!(matches!(
            fetch_closures(&c, ids).await,
            Err(GhError::Forbidden(_))
        ));
    }
    // A mutation variant through the same real path is refused unspawned.
    let q = closure_query(1).unwrap().replacen("query", "mutation", 1);
    let got = client::real_graphql_partial(&q, &[("id0", OPEN)], fake.env()).await;
    assert!(matches!(got, Err(GhError::Forbidden(_))), "{got:?}");
    assert!(fake.calls().is_empty(), "{:?}", fake.calls());
    // Sanity: the same fake does get called for a valid batch.
    fetch_closures(&c, &IDS).await.unwrap();
    assert_eq!(fake.calls().len(), 1);
}

// --- H2 clause 3 (#60): the parser never panics on malformed or truncated output (fuzzed) and every failure is a typed GhError ---

fn typed(r: &Result<Vec<NodeClosure>, GhError>) -> bool {
    matches!(
        r,
        Ok(_)
            | Err(GhError::Parse(_))
            | Err(GhError::GraphQl(_))
            | Err(GhError::RateLimited { .. })
    )
}

#[test]
fn h2_c3_wrong_shapes_are_parse_errors() {
    let v = fixture();
    let ids2 = [OPEN, MERGED];
    let mut cases: Vec<(&str, &[&str], Value)> = Vec::new();
    // Missing alias, extra alias, renamed alias.
    let mut missing = v.clone();
    missing["data"].as_object_mut().unwrap().remove("c2");
    cases.push(("missing alias", &IDS, missing));
    cases.push(("extra alias", &IDS[..3], {
        let mut x = v.clone();
        x.as_object_mut().unwrap().remove("errors");
        x
    }));
    let mut renamed = v.clone();
    let n = renamed["data"]
        .as_object_mut()
        .unwrap()
        .remove("c1")
        .unwrap();
    renamed["data"]["p1"] = n;
    cases.push(("renamed alias", &IDS, renamed));
    // No data or data of the wrong type.
    for bad in [
        json!({}),
        json!(null),
        json!([]),
        json!({"data": null}),
        json!({"data": []}),
        json!({"data": "x"}),
        json!({"data": {"c0": open_pr(OPEN), "c1": open_pr(MERGED)}, "errors": {}}),
    ] {
        cases.push(("no data", &ids2, bad));
    }
    // Node-level shapes.
    let node_cases: Vec<Value> = vec![
        json!(5),
        json!([]),
        json!({}),
        json!({"__typename": "PullRequest"}),
        json!({"__typename": "", "id": MERGED}),
        json!({"__typename": "PullRequest", "id": 5}),
        json!({"__typename": "PullRequest", "id": OPEN}), // wrong id
        json!({"__typename": "PullRequest", "id": MERGED, "merged": true,
               "mergedAt": "t", "closedAt": "t"}), // no state
        pr(MERGED, "DRAFT", true, json!("t"), json!("t")),
        pr(MERGED, "merged", true, json!("t"), json!("t")),
        json!({"__typename": "PullRequest", "id": MERGED, "state": "MERGED",
               "merged": "yes", "mergedAt": "t", "closedAt": "t"}),
        json!({"__typename": "PullRequest", "id": MERGED, "state": "MERGED",
               "merged": true, "closedAt": "t"}), // no mergedAt key
        pr(MERGED, "MERGED", true, json!(5), json!("t")),
        pr(MERGED, "MERGED", true, json!(""), json!("t")),
        // Inconsistent state.
        pr(MERGED, "MERGED", false, json!("t"), json!("t")),
        pr(MERGED, "MERGED", true, Value::Null, json!("t")),
        pr(MERGED, "MERGED", true, json!("t"), Value::Null),
        pr(MERGED, "CLOSED", true, json!("t"), json!("t")),
        pr(MERGED, "CLOSED", false, Value::Null, Value::Null),
        pr(MERGED, "OPEN", false, Value::Null, json!("t")),
        pr(MERGED, "OPEN", true, Value::Null, Value::Null),
    ];
    let node_vals: Vec<Value> = node_cases
        .into_iter()
        .map(|node| response(&[open_pr(OPEN), node]))
        .collect();
    for nv in node_vals {
        cases.push(("node shape", &ids2, nv));
    }
    // A not-found error for an alias that holds data.
    let mut contradicts = response(&[open_pr(OPEN), open_pr(MERGED)]);
    contradicts["errors"] = json!([{"type": "NOT_FOUND", "path": ["c1"], "message": "x"}]);
    cases.push(("not-found with data", &ids2, contradicts));
    for (what, ids, val) in cases {
        let got = parse_closures(ids, &val);
        assert!(
            matches!(got, Err(GhError::Parse(_))),
            "{what}: {val} -> {got:?}"
        );
    }
}

#[test]
fn h2_c3_batch_level_errors_fail_the_batch_typed() {
    let data = json!({"c0": open_pr(OPEN), "c1": Value::Null});
    let ids = [OPEN, GONE];
    let with = |errs: Value| json!({"data": data.clone(), "errors": errs});
    let graphql: Vec<Value> = vec![
        // Top-level errors: no path.
        json!([{"message": "Something went wrong while executing your query."}]),
        json!([{"type": "NOT_FOUND", "message": "x"}]),
        // A nested path, an unknown alias, a non-string path.
        json!([{"type": "NOT_FOUND", "path": ["c1", "state"], "message": "x"}]),
        json!([{"type": "NOT_FOUND", "path": ["c9"], "message": "x"}]),
        json!([{"type": "NOT_FOUND", "path": [1], "message": "x"}]),
        json!([{"type": "NOT_FOUND", "path": "c1", "message": "x"}]),
        // Another error type for a null node.
        json!([{"type": "INTERNAL", "path": ["c1"], "message": "x"}]),
        json!(["oops"]),
        // A tolerated entry next to a fatal one still fails.
        json!([{"type": "NOT_FOUND", "path": ["c1"], "message": "x"},
               {"message": "Bad credentials"}]),
    ];
    for errs in graphql {
        let got = parse_closures(&ids, &with(errs.clone()));
        assert!(
            matches!(got, Err(GhError::GraphQl(ref m)) if !m.is_empty()),
            "{errs} -> {got:?}"
        );
    }
    // An errors-only body (no data) is GraphQl, not Parse.
    let got = parse_closures(&ids, &json!({"errors": [{"message": "Bad credentials"}]}));
    assert!(matches!(got, Err(GhError::GraphQl(_))), "{got:?}");
    // Rate limits are their own variant, with or without data.
    for v in [
        json!({"errors": [{"type": "RATE_LIMITED", "message": "API rate limit exceeded for user ID 1."}]}),
        with(json!([{"message": "API rate limit exceeded"}])),
        with(
            json!([{"type": "NOT_FOUND", "path": ["c1"], "message": "x"},
                    {"type": "RATE_LIMITED", "message": "x"}]),
        ),
    ] {
        assert_eq!(
            parse_closures(&ids, &v),
            Err(GhError::RateLimited { reset: 0 }),
            "{v}"
        );
    }
}

/// Replace, drop or retype one random node of the hand-written response.
fn mutate(v: &mut Value, r: &mut Rng) {
    let mut ptr = String::new();
    let mut parent = String::new();
    let mut key: Option<String> = None;
    for _ in 0..(1 + r.below(6)) {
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
    match (&key, r.below(5)) {
        // Drop an object key.
        (Some(k), 0) => {
            if let Some(Value::Object(m)) = v.pointer_mut(&parent) {
                m.remove(k);
                return;
            }
        }
        // Rename an object key (an alias or a field).
        (Some(k), 1) => {
            if let Some(Value::Object(m)) = v.pointer_mut(&parent)
                && let Some(x) = m.remove(k)
            {
                m.insert(format!("{k}x"), x);
                return;
            }
        }
        _ => {}
    }
    let new = match r.below(9) {
        0 => Value::Null,
        1 => json!(r.next() as i64),
        2 => json!(OPEN),
        3 => json!([]),
        4 => json!({}),
        5 => json!(true),
        6 => json!("MERGED"),
        7 => json!("CLOSED"),
        _ => json!([null, 1, "x"]),
    };
    *v.pointer_mut(&ptr).unwrap() = new;
}

#[test]
fn h2_c3_fuzzed_fixture_mutations_never_panic_and_fail_typed() {
    let base = fixture();
    let mut r = Rng(0x5eed_0060);
    let (mut ok, mut err) = (0, 0);
    for _ in 0..4000 {
        let mut v = base.clone();
        for _ in 0..(1 + r.below(3)) {
            mutate(&mut v, &mut r);
        }
        let got = std::panic::catch_unwind(|| parse_closures(&IDS, &v))
            .unwrap_or_else(|_| panic!("parser panicked on {v}"));
        assert!(typed(&got), "untyped failure {got:?}");
        match got {
            Ok(list) => {
                ok += 1;
                assert_eq!(list.len(), IDS.len());
                for (c, id) in list.iter().zip(IDS) {
                    assert_eq!(c.node_id, id);
                }
            }
            Err(_) => err += 1,
        }
    }
    assert!(
        ok > 100 && err > 1000,
        "fuzz must hit both: ok={ok} err={err}"
    );
}

#[test]
fn h2_c3_truncated_or_byte_mutated_gh_output_is_a_typed_error() {
    let text = fixture_text();
    let body = text.trim_end();
    // Every strict prefix of the hand-written body.
    for cut in 0..body.len() {
        let res = std::panic::catch_unwind(|| {
            serde_json::from_str::<Value>(&body[..cut])
                .map_err(|e| GhError::Parse(e.to_string()))
                .and_then(|v| parse_closures(&IDS, &v))
        });
        assert!(matches!(res, Ok(Err(GhError::Parse(_)))), "cut at {cut}");
    }
    // Random byte flips: whatever parses as JSON is read typed.
    let mut r = Rng(0x0b17_0060);
    let bytes = body.as_bytes();
    let pool = b"{}[]\":,0123456789nultrfaseNOPENMRGDCLSc_ \\";
    for _ in 0..3000 {
        let mut b = bytes.to_vec();
        for _ in 0..(1 + r.below(4)) {
            let i = r.below(b.len());
            b[i] = pool[r.below(pool.len())];
        }
        let res = std::panic::catch_unwind(|| {
            std::str::from_utf8(&b)
                .map_err(|e| GhError::Parse(e.to_string()))
                .and_then(|s| {
                    serde_json::from_str::<Value>(s).map_err(|e| GhError::Parse(e.to_string()))
                })
                .and_then(|v| parse_closures(&IDS, &v))
        });
        let got = res.unwrap_or_else(|_| panic!("panicked on {}", String::from_utf8_lossy(&b)));
        assert!(typed(&got), "{got:?}");
    }
}

#[tokio::test]
async fn h2_c3_fake_gh_failures_map_to_typed_errors() {
    let rate = json!({"errors": [{"type": "RATE_LIMITED",
        "message": "API rate limit exceeded for user ID 1."}]})
    .to_string();
    let cases: Vec<(&str, String, &str, i32, GhError)> = vec![
        (
            "auth",
            String::new(),
            "To get started with GitHub CLI, please run:  gh auth login\n",
            4,
            GhError::NotAuthenticated,
        ),
        (
            "rate",
            rate,
            "gh: API rate limit exceeded for user ID 1.\n",
            1,
            GhError::RateLimited { reset: 0 },
        ),
        (
            "net",
            "not json".into(),
            "dial tcp 127.0.0.1:9: connect: connection refused\n",
            1,
            GhError::Network("dial tcp 127.0.0.1:9: connect: connection refused".into()),
        ),
        (
            "toperr",
            json!({"errors": [{"message": "Something went wrong"}]}).to_string(),
            "gh: Something went wrong\n",
            1,
            GhError::GraphQl(vec![json!({"message": "Something went wrong"}).to_string()]),
        ),
        (
            "garbage-ok",
            "{\"data\": {\"c0\"".into(),
            "",
            0,
            GhError::Parse(String::new()),
        ),
    ];
    for (tag, out, err, code, want) in cases {
        let fake = FakeGh::new(tag, &out, err, code);
        let c = PathClient { env: fake.env() };
        let got = fetch_closures(&c, &[OPEN]).await;
        match (&got, &want) {
            (Err(GhError::Parse(_)), GhError::Parse(_)) => {}
            _ => assert_eq!(got, Err(want), "{tag}"),
        }
        assert_eq!(fake.calls(), vec![expected_argv(&[OPEN])], "{tag}");
    }
    // No gh on PATH at all.
    let empty = std::env::temp_dir().join(format!("octoloco-no-gh-{}", std::process::id()));
    std::fs::create_dir_all(&empty).unwrap();
    let env: HashMap<OsString, OsString> =
        [(OsString::from("PATH"), OsString::from(empty.as_os_str()))].into();
    let got = fetch_closures(&PathClient { env }, &[OPEN]).await;
    let _ = std::fs::remove_dir(&empty);
    assert_eq!(got, Err(GhError::GhMissing));
}

// --- H2 clause 1 (#75): on a non-zero gh exit the partial-body path accepts only a JSON object carrying an errors array; any other JSON object (errors absent, null, a string or an object) is a typed failure from stderr, never data ---

const BAD_GATEWAY: &str = "gh: HTTP 502: Bad Gateway (https://api.github.com/graphql)\n";

/// Bodies a mutated "any JSON object" rule would hand on as data: each is
/// a valid answer for `[OPEN]` apart from its `errors` field.
fn bodies_without_an_errors_array() -> Vec<(&'static str, Value)> {
    let data = json!({"c0": open_pr(OPEN)});
    vec![
        ("absent", json!({"data": data.clone()})),
        ("null", json!({"data": data.clone(), "errors": null})),
        ("string", json!({"data": data.clone(), "errors": "boom"})),
        (
            "object",
            json!({"data": data.clone(), "errors": {"message": "boom"}}),
        ),
    ]
}

#[tokio::test]
async fn h2_c1_nonzero_exit_with_an_object_lacking_an_errors_array_is_a_typed_failure() {
    for (tag, body) in bodies_without_an_errors_array() {
        let fake = FakeGh::new(&format!("noerrs-{tag}"), &body.to_string(), BAD_GATEWAY, 1);
        let c = PathClient { env: fake.env() };
        let got = fetch_closures(&c, &[OPEN]).await;
        // Classified from stderr exactly like any failed gh call.
        assert_eq!(
            got,
            Err(GhError::Network(
                "gh: http 502: bad gateway (https://api.github.com/graphql)".into()
            )),
            "errors {tag}: {body}"
        );
        assert_eq!(fake.calls(), vec![expected_argv(&[OPEN])], "{tag}");
        // The raw path agrees: no value comes back at all.
        let raw = client::real_graphql_partial("query { x }", &[], fake.env()).await;
        assert!(matches!(raw, Err(GhError::Network(_))), "{tag}: {raw:?}");
    }
}

#[tokio::test]
async fn h2_c1_controls_the_same_body_on_exit_0_is_data_and_an_errors_array_on_exit_1_is_kept() {
    // Exit 0: the errors-less body is a normal answer, so the failure above
    // comes from the non-zero-exit rule, not from the body.
    let (_, body) = bodies_without_an_errors_array().remove(0);
    let fake = FakeGh::ok("noerrs-exit0", &body.to_string());
    let got = fetch_closures(&PathClient { env: fake.env() }, &[OPEN]).await;
    assert_eq!(
        got.map(|v| v[0].closure.clone()),
        Ok(found(PrState::Open, None, None))
    );
    // Exit 1 with a real errors array: the body is handed on for parsing.
    let partial = json!({"data": {"c0": Value::Null},
        "errors": [{"type": "NOT_FOUND", "path": ["c0"], "message": "x"}]});
    let fake = FakeGh::new("errs-array-exit1", &partial.to_string(), BAD_GATEWAY, 1);
    let got = fetch_closures(&PathClient { env: fake.env() }, &[OPEN]).await;
    assert_eq!(got.map(|v| v[0].closure.clone()), Ok(Closure::NotFound));
}

// --- H2 clause 1 (#77): on a non-zero gh exit an empty errors array is not an error body: with data, and with a null node, it is a typed failure classified from stderr, never data or NotFound ---

/// Bodies with `errors: []`: one carrying a valid answer for `[OPEN]`, one
/// carrying a null node. A rule that accepted any array would hand the
/// first on as data and read the second as a per-id outcome.
fn bodies_with_an_empty_errors_array() -> Vec<(&'static str, Value)> {
    vec![
        ("data", json!({"data": {"c0": open_pr(OPEN)}, "errors": []})),
        (
            "null-node",
            json!({"data": {"c0": Value::Null}, "errors": []}),
        ),
    ]
}

#[tokio::test]
async fn h2_c1_nonzero_exit_with_an_empty_errors_array_is_a_typed_failure_from_stderr() {
    let stderrs: [(&str, &str, GhError); 2] = [
        (
            "502",
            BAD_GATEWAY,
            GhError::Network("gh: http 502: bad gateway (https://api.github.com/graphql)".into()),
        ),
        (
            "auth",
            "To get started with GitHub CLI, please run:  gh auth login\n",
            GhError::NotAuthenticated,
        ),
    ];
    for (tag, body) in bodies_with_an_empty_errors_array() {
        for (etag, stderr, want) in &stderrs {
            let name = format!("emptyerrs-{tag}-{etag}");
            let fake = FakeGh::new(&name, &body.to_string(), stderr, 1);
            let got = fetch_closures(&PathClient { env: fake.env() }, &[OPEN]).await;
            // Classified from stderr: never data, never a per-id NotFound.
            assert_eq!(got, Err(want.clone()), "{name}: {body}");
            assert_eq!(fake.calls(), vec![expected_argv(&[OPEN])], "{name}");
            // The raw path agrees: no value comes back at all.
            let raw = client::real_graphql_partial("query { x }", &[], fake.env()).await;
            assert_eq!(raw, Err(want.clone()), "{name}: raw");
        }
    }
}

#[tokio::test]
async fn h2_c1_controls_one_error_in_the_array_on_exit_1_is_kept() {
    // The same null-node body with one NOT_FOUND entry is a real error
    // body: it is handed on and read as NotFound, so the failure above
    // comes from the array being empty, not from the null node.
    let body = json!({"data": {"c0": Value::Null},
        "errors": [{"type": "NOT_FOUND", "path": ["c0"], "message": "x"}]});
    let fake = FakeGh::new("emptyerrs-control", &body.to_string(), BAD_GATEWAY, 1);
    let got = fetch_closures(&PathClient { env: fake.env() }, &[OPEN]).await;
    assert_eq!(got.map(|v| v[0].closure.clone()), Ok(Closure::NotFound));
}

// --- S11 clause 2 (#75): the fixtures README states plainly that closure_batch.json was written by hand to GitHub's response shape and not recorded live, and gives the recording steps as an argument array ---

fn readme_closure_section() -> String {
    let text = std::fs::read_to_string("tests/fixtures/README.md").unwrap();
    let start = text
        .find("## PR closure state by node id")
        .expect("closure section");
    let rest = &text[start + 2..];
    let end = rest.find("\n## ").unwrap_or(rest.len());
    text[start..start + 2 + end].to_string()
}

#[test]
fn s11_c2_readme_says_closure_batch_was_written_by_hand_not_recorded_live() {
    let s = readme_closure_section();
    let flat = s.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains("`closure_batch.json` was WRITTEN BY HAND to GitHub's response shape"),
        "{flat}"
    );
    assert!(flat.contains("It was NOT recorded live"), "{flat}");
    // No sentence claims the committed file came from a live run or was sanitized.
    for claim in [
        "was recorded from",
        "is sanitized",
        "committed file is sanitized",
    ] {
        assert!(!flat.contains(claim), "README still claims: {claim}");
    }
    // The hand-written rate-limit fixtures are labelled the same way.
    for f in [
        "closure_rate_limited.json",
        "closure_rate_limited_reset.json",
    ] {
        assert!(flat.contains(f), "{f}");
    }
    assert!(flat.contains("are also WRITTEN BY HAND, not recorded live"));
}

/// Read the bracketed recording array: each element is `"lit"` or
/// `"lit" + NAME`, with NAME substituted from `names`.
fn readme_argv(section: &str, names: &HashMap<&str, String>) -> Vec<String> {
    let open = section.find("\n    [").expect("indented argument array") + 5;
    let close = open + section[open..].find(']').expect("array end");
    section[open + 1..close]
        .split(',')
        .map(|el| {
            let el = el.trim();
            let (lit, var) = match el.split_once('+') {
                Some((l, v)) => (l.trim(), Some(v.trim())),
                None => (el, None),
            };
            assert!(
                lit.len() >= 2 && lit.starts_with('"') && lit.ends_with('"'),
                "element is not a quoted string: {el}"
            );
            let mut s = lit[1..lit.len() - 1].to_string();
            if let Some(v) = var {
                s.push_str(names.get(v).unwrap_or_else(|| panic!("unknown {v}")));
            }
            s
        })
        .collect()
}

#[test]
fn s11_c2_readme_recording_steps_are_the_exact_gh_argument_array() {
    let s = readme_closure_section();
    let names: HashMap<&str, String> = [
        ("closure_query(4)", closure_query(4).unwrap()),
        ("ID_OPEN", OPEN.to_string()),
        ("ID_MERGED", MERGED.to_string()),
        ("ID_CLOSED", CLOSED.to_string()),
        ("ID_DELETED", GONE.to_string()),
    ]
    .into();
    // The README array, filled in, is the argv the real path spawns.
    assert_eq!(readme_argv(&s, &names), expected_argv(&IDS));
    assert!(allowlist::check(&readme_argv(&s, &names)).is_ok());
    // Argument array, never a shell line.
    let flat = s.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(flat.contains("Record with an argument array, never a shell string"));
    for shell in ["gh api graphql", "$ gh", "| ", "> closure"] {
        assert!(!s.contains(shell), "shell-line form in README: {shell}");
    }
}

// --- H2 clause 3 (#75): RateLimited from the closure path carries the reset when the body provides one (a strict resetAt DateTime) and zero otherwise, proved with a fixture with and without a reset ---

/// 2026-11-19T15:00:00Z, the reset in closure_rate_limited_reset.json.
const FIXTURE_RESET: i64 = 1_795_100_400;

fn rate_fixture(name: &str) -> String {
    std::fs::read_to_string(format!("tests/fixtures/{name}")).unwrap()
}

#[test]
fn h2_c3_rate_limited_fixture_without_a_reset_reads_zero() {
    let v: Value = serde_json::from_str(&rate_fixture("closure_rate_limited.json")).unwrap();
    // GitHub's shape: a type and a message, no reset anywhere.
    assert_eq!(v["errors"][0]["type"], "RATE_LIMITED");
    assert!(v.get("data").is_none());
    assert_eq!(
        parse_closures(&[OPEN], &v),
        Err(GhError::RateLimited { reset: 0 })
    );
}

#[test]
fn h2_c3_rate_limited_fixture_with_a_reset_carries_it_as_epoch_seconds() {
    let v: Value = serde_json::from_str(&rate_fixture("closure_rate_limited_reset.json")).unwrap();
    assert_eq!(v["data"]["rateLimit"]["resetAt"], "2026-11-19T15:00:00Z");
    assert_eq!(
        parse_closures(&[OPEN], &v),
        Err(GhError::RateLimited {
            reset: FIXTURE_RESET
        })
    );
}

#[tokio::test]
async fn h2_c3_fake_gh_rate_limit_bodies_carry_the_reset_or_zero() {
    let stderr = "gh: API rate limit exceeded for user ID 1.\n";
    for (tag, file, want) in [
        ("rl-none", "closure_rate_limited.json", 0),
        ("rl-reset", "closure_rate_limited_reset.json", FIXTURE_RESET),
    ] {
        let fake = FakeGh::new(tag, &rate_fixture(file), stderr, 1);
        let got = fetch_closures(&PathClient { env: fake.env() }, &[OPEN]).await;
        assert_eq!(got, Err(GhError::RateLimited { reset: want }), "{tag}");
        assert_eq!(fake.calls(), vec![expected_argv(&[OPEN])], "{tag}");
    }
}

#[test]
fn h2_c3_reset_sources_on_the_error_and_their_precedence() {
    let err = |extra: Value| {
        let mut e = json!({"type": "RATE_LIMITED", "message": "x"});
        e.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        e
    };
    let at = "2026-11-19T15:00:00Z";
    let later = "2026-11-19T16:00:00Z";
    let cases = [
        (
            json!({"errors": [err(json!({"extensions": {"resetAt": at}}))]}),
            FIXTURE_RESET,
        ),
        (
            json!({"errors": [err(json!({"resetAt": at}))]}),
            FIXTURE_RESET,
        ),
        // The error's own reset wins over data.rateLimit.
        (
            json!({"data": {"rateLimit": {"resetAt": later}},
                   "errors": [err(json!({"extensions": {"resetAt": at}}))]}),
            FIXTURE_RESET,
        ),
        // A malformed error reset falls through to data.rateLimit.
        (
            json!({"data": {"rateLimit": {"resetAt": later}},
                   "errors": [err(json!({"resetAt": "soon"}))]}),
            FIXTURE_RESET + 3600,
        ),
        // A resetAt on a tolerated NOT_FOUND entry is not a rate-limit reset.
        (
            json!({"data": {"c0": Value::Null},
                   "errors": [{"type": "NOT_FOUND", "path": ["c0"], "message": "x",
                               "extensions": {"resetAt": later}},
                              err(json!({}))]}),
            0,
        ),
    ];
    for (v, want) in cases {
        assert_eq!(
            parse_closures(&[OPEN], &v),
            Err(GhError::RateLimited { reset: want }),
            "{v}"
        );
    }
}

// --- H2 clause 3 (#77): on one rate-limit error carrying both, extensions.resetAt wins over the error's own resetAt ---

#[test]
fn h2_c3_extensions_reset_wins_over_the_errors_own_reset_on_the_same_error() {
    let at = "2026-11-19T15:00:00Z";
    let later = "2026-11-19T16:00:00Z";
    // Both orders of the two values, so a swapped precedence fails one of
    // them whichever value it would pick.
    for (ext, own, want) in [
        (at, later, FIXTURE_RESET),
        (later, at, FIXTURE_RESET + 3600),
    ] {
        let v = json!({"errors": [{"type": "RATE_LIMITED", "message": "x",
            "resetAt": own, "extensions": {"resetAt": ext}}]});
        assert_eq!(
            parse_closures(&[OPEN], &v),
            Err(GhError::RateLimited { reset: want }),
            "{v}"
        );
        assert_eq!(rate_limit_reset(&v), want, "{v}");
    }
}

#[test]
fn h2_c3_free_text_and_malformed_resets_read_zero_never_a_guess() {
    let bad: Vec<Value> = vec![
        json!("2026-11-19 15:00:00Z"),
        json!("2026-11-19T15:00:00+00:00"),
        json!("2026-11-19T15:00:00.123Z"),
        json!("2026-11-19T15:00:00z"),
        json!("2026-11-19T15:00:00"),
        json!("2026-02-29T00:00:00Z"),
        json!("2100-02-29T00:00:00Z"),
        json!("2026-04-31T00:00:00Z"),
        json!("2026-13-01T00:00:00Z"),
        json!("2026-00-10T00:00:00Z"),
        json!("2026-11-00T00:00:00Z"),
        json!("2026-11-19T24:00:00Z"),
        json!("2026-11-19T23:60:00Z"),
        json!("2026-11-19T23:59:60Z"),
        json!("1969-12-31T23:59:59Z"),
        json!("+026-11-19T15:00:00Z"),
        json!("2026-11-1９T15:00:00Z"),
        json!("1795100400"),
        json!(1_795_100_400),
        json!(""),
        json!(null),
        json!({"at": "2026-11-19T15:00:00Z"}),
    ];
    for b in &bad {
        if let Some(s) = b.as_str() {
            assert_eq!(parse_reset_at(s), None, "{s}");
        }
        for v in [
            json!({"errors": [{"type": "RATE_LIMITED", "message": "x", "resetAt": b}]}),
            json!({"errors": [{"type": "RATE_LIMITED", "message": "x",
                               "extensions": {"resetAt": b}}]}),
            json!({"data": {"rateLimit": {"resetAt": b}},
                   "errors": [{"type": "RATE_LIMITED", "message": "x"}]}),
        ] {
            assert_eq!(
                parse_closures(&[OPEN], &v),
                Err(GhError::RateLimited { reset: 0 }),
                "{v}"
            );
        }
    }
    // Times and numbers in the message are never read.
    for msg in [
        "API rate limit exceeded. Resets at 2026-11-19T15:00:00Z.",
        "rate limit exceeded; retry-after: 60",
        "API rate limit exceeded, x-ratelimit-reset 1795100400",
    ] {
        let v = json!({"errors": [{"type": "RATE_LIMITED", "message": msg}]});
        assert_eq!(
            parse_closures(&[OPEN], &v),
            Err(GhError::RateLimited { reset: 0 }),
            "{msg}"
        );
    }
}

#[test]
fn h2_c3_reset_at_matches_an_independent_day_count() {
    assert_eq!(parse_reset_at("1970-01-01T00:00:00Z"), Some(0));
    assert_eq!(parse_reset_at("2024-02-29T23:59:59Z"), Some(1_709_251_199));
    assert_eq!(parse_reset_at("2026-11-19T15:00:00Z"), Some(FIXTURE_RESET));
    assert_eq!(parse_reset_at("2000-02-29T12:34:56Z"), Some(951_827_696));
    // Walk every day from 1970 through 2104 by counting, independently of
    // the civil-date formula.
    let mut days: i64 = 0;
    for y in 1970..=2104 {
        let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
        let months = [
            31,
            if leap { 29 } else { 28 },
            31,
            30,
            31,
            30,
            31,
            31,
            30,
            31,
            30,
            31,
        ];
        for (m, dim) in months.iter().enumerate() {
            for d in 1..=*dim {
                let s = format!("{y:04}-{:02}-{d:02}T01:02:03Z", m + 1);
                assert_eq!(parse_reset_at(&s), Some(days * 86_400 + 3723), "{s}");
                days += 1;
            }
            let over = format!("{y:04}-{:02}-{:02}T00:00:00Z", m + 1, dim + 1);
            assert_eq!(parse_reset_at(&over), None, "{over}");
        }
    }
}

// --- S11 clause 2 (#77): the hand-written closure fixtures are never called live captures in test names, test comments or the fixtures README header ---

/// The word for a live capture, built so this guard's own source never
/// spells it.
fn live_word(suffix: &str) -> String {
    format!("{}{}{suffix}", "rec", "ord")
}

#[test]
fn s11_c2_test_names_and_comments_never_call_the_hand_written_fixture_live() {
    let src = include_str!("closure_tests.rs");
    let (ed, ing) = (live_word("ed"), live_word("ing"));
    // The only allowed uses describe the absence of, or the steps for, a
    // live capture.
    let allowed = [
        format!("not {ed} live"),
        format!("not_{ed}_live"),
        format!("{ing} steps"),
        format!("{ing}_steps"),
        format!("{ing} array"),
    ];
    for (n, line) in src.lines().enumerate() {
        let t = line.trim_start();
        let named = t.starts_with("fn ") || t.starts_with("async fn ");
        if !(named || t.starts_with("//")) {
            continue;
        }
        let mut rest = t.to_lowercase();
        for a in &allowed {
            rest = rest.replace(a.as_str(), "");
        }
        assert!(
            !rest.contains(&ed) && !rest.contains(&ing),
            "line {}: {line}",
            n + 1
        );
    }
}

#[test]
fn s11_c2_fixtures_readme_header_does_not_call_every_fixture_live() {
    let text = std::fs::read_to_string("tests/fixtures/README.md").unwrap();
    let header = &text[..text.find("\n## ").expect("a section")];
    let flat = header.split_whitespace().collect::<Vec<_>>().join(" ");
    let blanket = format!("{} `gh` JSON", {
        let mut w = live_word("ed");
        w.replace_range(..1, "R");
        w
    });
    assert!(!flat.contains(&blanket), "{flat}");
    assert!(
        flat.contains("the closure files (`closure_*.json`) were written by hand"),
        "{flat}"
    );
}
