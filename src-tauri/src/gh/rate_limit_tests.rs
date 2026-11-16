use super::check::*;
use super::client::{FixtureGhClient, GhClient};
use super::error::GhError;
use serde_json::{Value, json};

fn load(name: &str) -> String {
    std::fs::read_to_string(format!("tests/fixtures/{name}")).expect("fixture")
}

fn fixture() -> FixtureGhClient {
    let files = [
        ("auth_status", "auth_status.txt"),
        ("viewer", "viewer.json"),
        ("rate_limit", "rate_limit.json"),
        ("my_teams", "my_teams.json"),
    ]
    .into_iter()
    .map(|(k, f)| (k.to_string(), load(f)))
    .collect();
    FixtureGhClient { files }
}

#[derive(Default)]
struct MemCache {
    teams: Vec<MyTeam>,
    samples: Vec<RateSample>,
}
impl GhCache for MemCache {
    fn replace_my_teams(&mut self, t: &[MyTeam]) {
        self.teams = t.to_vec();
    }
    fn log_rate_limits(&mut self, s: &[RateSample]) {
        self.samples.extend_from_slice(s);
    }
}

/// A client whose every call fails with the given error.
type Mk = fn() -> GhError;
struct Failing(Mk);
impl GhClient for Failing {
    async fn auth_status(&self) -> Result<String, GhError> {
        Err((self.0)())
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        Err((self.0)())
    }
    async fn graphql(&self, _: &str, _: &[(&str, &str)]) -> Result<Value, GhError> {
        Err((self.0)())
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        Err((self.0)())
    }
    async fn my_teams(&self, _page: u32) -> Result<Value, GhError> {
        Err((self.0)())
    }
}

#[tokio::test]
async fn check_reports_everything_from_fixtures() {
    let st = check_gh(&fixture()).await.unwrap();
    assert!(st.installed && st.authenticated && st.has_read_org);
    assert_eq!(st.user.as_deref(), Some("octocat"));
    assert_eq!(st.scopes, ["read:org", "repo"]);
    let g = st
        .rate_limits
        .iter()
        .find(|s| s.resource == "graphql")
        .unwrap();
    assert_eq!((g.remaining, g.limit), (4990, 5000));
    assert_eq!(st.rate_limits.len(), 3);
}

#[tokio::test]
async fn teams_are_parsed_and_cached() {
    let mut k = MemCache::default();
    let teams = refresh_my_teams(&fixture(), &mut k).await.unwrap();
    let want = vec![
        MyTeam {
            org_login: "example-org".into(),
            team_slug: "core".into(),
        },
        MyTeam {
            org_login: "example-org".into(),
            team_slug: "docs".into(),
        },
    ];
    assert_eq!(teams, want);
    assert_eq!(k.teams, want);
    let s = sample_rate_limits(&fixture(), &mut k).await.unwrap();
    assert_eq!(k.samples, s);
}

#[tokio::test]
async fn failures_map_to_typed_errors() {
    let cases: [(Mk, bool, bool); 2] = [
        (|| GhError::GhMissing, false, false),
        (|| GhError::NotAuthenticated, true, false),
    ];
    for (mk, installed, authed) in cases {
        let st = check_gh(&Failing(mk)).await.unwrap();
        assert_eq!((st.installed, st.authenticated), (installed, authed));
    }
    let others: [Mk; 3] = [
        || GhError::Network("x".into()),
        || GhError::RateLimited { reset: 5 },
        || GhError::GraphQl(vec!["e".into()]),
    ];
    for mk in others {
        assert_eq!(check_gh(&Failing(mk)).await.unwrap_err(), mk());
        let mut k = MemCache::default();
        assert_eq!(
            refresh_my_teams(&Failing(mk), &mut k).await.unwrap_err(),
            mk()
        );
    }
}

#[test]
fn parse_failures_are_parse_errors() {
    let bad_rate = [
        json!({}),
        json!({"resources": {}}),
        json!({"resources": {"core": {"limit": 1}}}),
    ];
    for v in bad_rate {
        assert!(
            matches!(parse_rate_limits(&v), Err(GhError::Parse(_))),
            "{v}"
        );
    }
    let bad_teams = [
        json!({}),
        json!([{"slug": "a"}]),
        json!([{"organization": {"login": "o"}}]),
    ];
    for v in bad_teams {
        assert!(matches!(parse_teams(&v), Err(GhError::Parse(_))), "{v}");
    }
}

#[test]
fn scopes_table() {
    let cases = [
        (
            "  - Token scopes: 'read:org', 'repo'",
            vec!["read:org", "repo"],
        ),
        ("  - Token scopes: 'repo'", vec!["repo"]),
        ("no scopes line", vec![]),
    ];
    for (text, want) in cases {
        assert_eq!(parse_scopes(text), want, "{text}");
    }
}

/// Fixture client that fails exactly one operation, so a swallowed error
/// in any single arm of `check_gh` cannot be masked by another call.
struct FailOne {
    op: &'static str,
    err: Mk,
    inner: FixtureGhClient,
}
impl FailOne {
    fn gate(&self, op: &str) -> Result<(), GhError> {
        if self.op == op {
            Err((self.err)())
        } else {
            Ok(())
        }
    }
}
impl GhClient for FailOne {
    async fn auth_status(&self) -> Result<String, GhError> {
        self.gate("auth_status")?;
        self.inner.auth_status().await
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        self.gate("viewer")?;
        self.inner.viewer().await
    }
    async fn graphql(&self, q: &str, v: &[(&str, &str)]) -> Result<Value, GhError> {
        self.gate("graphql")?;
        self.inner.graphql(q, v).await
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        self.gate("rate_limit")?;
        self.inner.rate_limit().await
    }
    async fn my_teams(&self, page: u32) -> Result<Value, GhError> {
        self.gate("my_teams")?;
        self.inner.my_teams(page).await
    }
}

#[tokio::test]
async fn single_failing_call_returns_its_typed_error() {
    let errs: [Mk; 4] = [
        || GhError::Network("n".into()),
        || GhError::RateLimited { reset: 9 },
        || GhError::GraphQl(vec!["g".into()]),
        || GhError::Parse("p".into()),
    ];
    for mk in errs {
        for op in ["auth_status", "viewer", "rate_limit"] {
            let c = FailOne {
                op,
                err: mk,
                inner: fixture(),
            };
            assert_eq!(check_gh(&c).await.unwrap_err(), mk(), "check_gh {op}");
        }
        let c = FailOne {
            op: "my_teams",
            err: mk,
            inner: fixture(),
        };
        let mut k = MemCache::default();
        assert_eq!(refresh_my_teams(&c, &mut k).await.unwrap_err(), mk());
        assert!(k.teams.is_empty());
        let c = FailOne {
            op: "rate_limit",
            err: mk,
            inner: fixture(),
        };
        assert_eq!(sample_rate_limits(&c, &mut k).await.unwrap_err(), mk());
        assert!(k.samples.is_empty());
    }
    // Missing/unauthenticated gh is only a status on auth_status; elsewhere it is an error.
    for op in ["viewer", "rate_limit"] {
        let c = FailOne {
            op,
            err: || GhError::NotAuthenticated,
            inner: fixture(),
        };
        assert_eq!(
            check_gh(&c).await.unwrap_err(),
            GhError::NotAuthenticated,
            "{op}"
        );
    }
}

/// No `Token scopes:` line means scopes are unknown: reported as empty and
/// read:org as NOT granted (we never assume a permission we cannot see).
#[tokio::test]
async fn read_org_flag_follows_scopes() {
    let cases = [
        (
            "  - Token scopes: 'read:org', 'repo'",
            vec!["read:org", "repo"],
            true,
        ),
        ("  - Token scopes: 'repo'", vec!["repo"], false),
        (
            "  - Token scopes: 'repo', 'read:org'",
            vec!["repo", "read:org"],
            true,
        ),
        ("  - Token scopes: 'admin:org'", vec!["admin:org"], false),
        ("  - Active account: true", vec![], false),
    ];
    for (text, scopes, want) in cases {
        let mut c = fixture();
        c.files.insert("auth_status".into(), text.into());
        let st = check_gh(&c).await.unwrap();
        assert_eq!(st.scopes, scopes, "{text}");
        assert_eq!(st.has_read_org, want, "{text}");
    }
}

fn with_file(key: &str, body: &str) -> FixtureGhClient {
    let mut c = fixture();
    c.files.insert(key.into(), body.into());
    c
}

fn is_parse<T: std::fmt::Debug>(r: Result<T, GhError>) -> bool {
    matches!(r, Err(GhError::Parse(_)))
}

/// Valid JSON in the wrong shape must be Err(Parse), never a defaulted Ok,
/// and a failed teams refresh must leave the cache untouched.
#[tokio::test]
async fn wrong_shape_teams_is_parse_and_keeps_cache() {
    let bodies = [
        r#"[{"slug":"a"}]"#,
        r#"[{"organization":{"login":"o"}}]"#,
        "null",
        r#""teams""#,
        r#"{"slug":"a"}"#,
        "[1]",
        r#"[{"slug":1,"organization":{"login":"o"}}]"#,
    ];
    let old = vec![MyTeam {
        org_login: "old".into(),
        team_slug: "keep".into(),
    }];
    for body in bodies {
        let mut k = MemCache {
            teams: old.clone(),
            samples: Vec::new(),
        };
        let r = refresh_my_teams(&with_file("my_teams", body), &mut k).await;
        assert!(is_parse(r), "{body}");
        assert_eq!(k.teams, old, "cache wiped by {body}");
    }
}

#[tokio::test]
async fn wrong_shape_rate_limit_is_parse_everywhere() {
    let r = |res: &str| format!(r#"{{"resources":{res}}}"#);
    let bodies = [
        "{}".to_string(),
        "null".into(),
        r#""x""#.into(),
        "[]".into(),
        r#"{"resources":null}"#.into(),
        r(
            r#"{"core":{"limit":5000,"remaining":-1,"reset":1},"graphql":{"limit":5,"remaining":1,"reset":1},"search":{"limit":5,"remaining":1,"reset":1}}"#,
        ),
        r(r#"{"core":{"limit":5000,"remaining":1,"reset":1}}"#),
        // Out of u32 range must be Parse, never silently 0.
        r(
            r#"{"core":{"limit":5000,"remaining":4294967296,"reset":1},"graphql":{"limit":5,"remaining":1,"reset":1},"search":{"limit":5,"remaining":1,"reset":1}}"#,
        ),
        r(
            r#"{"core":{"limit":4294967296,"remaining":1,"reset":1},"graphql":{"limit":5,"remaining":1,"reset":1},"search":{"limit":5,"remaining":1,"reset":1}}"#,
        ),
        r(
            r#"{"core":{"limit":5000,"remaining":1,"reset":4294967296},"graphql":{"limit":5,"remaining":1,"reset":1},"search":{"limit":5,"remaining":1,"reset":1}}"#,
        ),
    ];
    for body in bodies {
        let c = with_file("rate_limit", &body);
        assert!(is_parse(check_gh(&c).await), "check_gh {body}");
        let mut k = MemCache::default();
        assert!(
            is_parse(sample_rate_limits(&c, &mut k).await),
            "sample {body}"
        );
        assert!(k.samples.is_empty(), "logged {body}");
    }
}

/// An authenticated gh whose viewer has no string login is a Parse error:
/// user is always Some when authenticated (we chose "absent" = malformed).
#[tokio::test]
async fn wrong_shape_viewer_is_parse() {
    for body in [
        "{}",
        r#"{"login":5}"#,
        "null",
        r#"{"login":null}"#,
        "[]",
        r#""octocat""#,
    ] {
        let c = with_file("viewer", body);
        assert!(is_parse(check_gh(&c).await), "{body}");
    }
    let st = check_gh(&fixture()).await.unwrap();
    assert_eq!(st.user.as_deref(), Some("octocat"));
}

fn team_page(from: usize, n: usize) -> String {
    let items: Vec<Value> = (from..from + n)
        .map(|i| json!({"slug": format!("team-{i}"), "organization": {"login": "example-org"}}))
        .collect();
    serde_json::to_string(&items).unwrap()
}

#[tokio::test]
async fn teams_are_fetched_across_pages() {
    use crate::gh::client::TEAMS_PAGE_SIZE as N;
    let mut c = fixture();
    c.files.insert("my_teams".into(), team_page(0, N));
    c.files.insert("my_teams_2".into(), team_page(N, 5));
    let mut k = MemCache::default();
    let teams = refresh_my_teams(&c, &mut k).await.unwrap();
    assert_eq!(teams.len(), N + 5);
    assert_eq!(k.teams, teams);
    assert_eq!(teams[N].team_slug, format!("team-{N}"));
    // A missing second page is an error and nothing is cached.
    let mut c = fixture();
    c.files.insert("my_teams".into(), team_page(0, N));
    let mut k = MemCache::default();
    assert!(is_parse(refresh_my_teams(&c, &mut k).await));
    assert!(k.teams.is_empty());
    // A bad second page leaves the cache untouched.
    let mut c = fixture();
    c.files.insert("my_teams".into(), team_page(0, N));
    c.files
        .insert("my_teams_2".into(), r#"[{"slug":"x"}]"#.into());
    let old = vec![MyTeam {
        org_login: "old".into(),
        team_slug: "keep".into(),
    }];
    let mut k = MemCache {
        teams: old.clone(),
        samples: Vec::new(),
    };
    assert!(is_parse(refresh_my_teams(&c, &mut k).await));
    assert_eq!(k.teams, old);
}

#[tokio::test]
async fn empty_names_are_parse_and_never_cached() {
    let old = vec![MyTeam {
        org_login: "old".into(),
        team_slug: "keep".into(),
    }];
    let bodies = [
        r#"[{"slug":"","organization":{"login":"o"}}]"#,
        r#"[{"slug":"a","organization":{"login":""}}]"#,
        r#"[{"slug":"ok","organization":{"login":"o"}},{"slug":"","organization":{"login":""}}]"#,
    ];
    for body in bodies {
        let mut k = MemCache {
            teams: old.clone(),
            samples: Vec::new(),
        };
        assert!(
            is_parse(refresh_my_teams(&with_file("my_teams", body), &mut k).await),
            "{body}"
        );
        assert_eq!(k.teams, old, "{body}");
    }
    for body in [r#"{"login":""}"#] {
        assert!(
            is_parse(check_gh(&with_file("viewer", body)).await),
            "{body}"
        );
    }
}

#[tokio::test]
async fn unterminated_scope_quote_is_not_read_org() {
    let cases = [
        ("  - Token scopes: 'repo', 'read:org", vec!["repo"], false),
        ("  - Token scopes: 'read:org", vec![], false),
        (
            "  - Token scopes: 'repo', 'read:org'",
            vec!["repo", "read:org"],
            true,
        ),
    ];
    for (text, scopes, want) in cases {
        let c = with_file("auth_status", text);
        let st = check_gh(&c).await.unwrap();
        assert_eq!(st.scopes, scopes, "{text}");
        assert_eq!(st.has_read_org, want, "{text}");
    }
}

/// A server whose every team page is full, forever.
struct AlwaysFull {
    calls: std::cell::Cell<u32>,
}
impl GhClient for AlwaysFull {
    async fn auth_status(&self) -> Result<String, GhError> {
        Err(GhError::GhMissing)
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        Err(GhError::GhMissing)
    }
    async fn graphql(&self, _: &str, _: &[(&str, &str)]) -> Result<Value, GhError> {
        Err(GhError::GhMissing)
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        Err(GhError::GhMissing)
    }
    async fn my_teams(&self, page: u32) -> Result<Value, GhError> {
        self.calls.set(self.calls.get() + 1);
        let n = crate::gh::client::TEAMS_PAGE_SIZE;
        parse_value(&team_page(page as usize * n, n))
    }
}

fn parse_value(s: &str) -> Result<Value, GhError> {
    serde_json::from_str(s).map_err(|e| GhError::Parse(e.to_string()))
}

#[tokio::test]
async fn team_page_cap_stops_an_endless_server() {
    let c = AlwaysFull {
        calls: std::cell::Cell::new(0),
    };
    let old = vec![MyTeam {
        org_login: "old".into(),
        team_slug: "keep".into(),
    }];
    let mut k = MemCache {
        teams: old.clone(),
        samples: Vec::new(),
    };
    assert!(is_parse(refresh_my_teams(&c, &mut k).await));
    assert_eq!(c.calls.get(), crate::gh::check::MAX_TEAM_PAGES);
    assert_eq!(crate::gh::check::MAX_TEAM_PAGES, 50);
    assert_eq!(k.teams, old, "cache must be untouched past the cap");
}

#[tokio::test]
async fn names_are_trimmed_and_control_chars_rejected() {
    let bad = [
        r#"[{"slug":"   ","organization":{"login":"o"}}]"#,
        r#"[{"slug":"a","organization":{"login":"\t\n"}}]"#,
        r#"[{"slug":"a\u0000b","organization":{"login":"o"}}]"#,
        r#"[{"slug":"a","organization":{"login":"o\u001b[0m"}}]"#,
        r#"[{"slug":"a\nb","organization":{"login":"o"}}]"#,
    ];
    for body in bad {
        let mut k = MemCache::default();
        assert!(
            is_parse(refresh_my_teams(&with_file("my_teams", body), &mut k).await),
            "{body}"
        );
        assert!(k.teams.is_empty(), "{body}");
    }
    for body in [
        r#"{"login":"   "}"#,
        r#"{"login":"a\u0007"}"#,
        r#"{"login":" "}"#,
    ] {
        assert!(
            is_parse(check_gh(&with_file("viewer", body)).await),
            "{body}"
        );
    }
    // Surrounding whitespace is trimmed, not kept.
    let mut k = MemCache::default();
    let body = r#"[{"slug":" core ","organization":{"login":" example-org\n"}}]"#;
    let t = refresh_my_teams(&with_file("my_teams", body), &mut k)
        .await
        .unwrap();
    assert_eq!(
        t,
        [MyTeam {
            org_login: "example-org".into(),
            team_slug: "core".into()
        }]
    );
    let st = check_gh(&with_file("viewer", r#"{"login":" octocat "}"#))
        .await
        .unwrap();
    assert_eq!(st.user.as_deref(), Some("octocat"));
}
