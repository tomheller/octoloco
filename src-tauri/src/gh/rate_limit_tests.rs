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
    async fn my_teams(&self) -> Result<Value, GhError> {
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
