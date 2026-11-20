//! H3 (#88): `check_gh` reports installed, authenticated, user, scopes
//! (incl. `read:org`) and rate limits; missing scopes and bad answers come
//! back typed, never as a panic.

use super::{
    check::*,
    client::{FixtureGhClient, GhClient},
    error::GhError,
};
use serde_json::Value;

fn load(name: &str) -> String {
    std::fs::read_to_string(format!("tests/fixtures/{name}")).expect("fixture")
}

/// The sanitized fixtures `check_gh` reads.
fn fixture() -> FixtureGhClient {
    let files = [
        ("auth_status", "auth_status.txt"),
        ("viewer", "viewer.json"),
        ("rate_limit", "rate_limit.json"),
    ]
    .into_iter()
    .map(|(k, f)| (k.to_string(), load(f)))
    .collect();
    FixtureGhClient { files }
}

fn with(key: &str, body: &str) -> FixtureGhClient {
    let mut c = fixture();
    c.files.insert(key.into(), body.into());
    c
}

/// The fixture's `auth status` with its scope line replaced.
fn auth_with_scopes(line: Option<&str>) -> String {
    load("auth_status.txt")
        .lines()
        .filter_map(|l| {
            if l.contains("Token scopes:") {
                line.map(|s| format!("  - Token scopes: {s}"))
            } else {
                Some(l.to_string())
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Every call fails with the same error.
struct Failing(fn() -> GhError);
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
    async fn my_teams(&self, _: u32) -> Result<Value, GhError> {
        Err((self.0)())
    }
}

/// `check_gh` itself: a panic would fail the test, so every case below
/// proves a value or a typed error comes back.
async fn checked<C: GhClient>(c: &C) -> Result<GhStatus, GhError> {
    check_gh(c).await
}

// --- H3 clause 1 (#88): installed, authenticated, user, scopes incl. read:org, and rate limits ---

#[tokio::test]
async fn h3_c1_reports_every_field_from_the_fixtures() {
    let st = check_gh(&fixture()).await.unwrap();
    assert_eq!(
        st,
        GhStatus {
            installed: true,
            authenticated: true,
            user: Some("octocat".into()),
            scopes: vec!["read:org".into(), "repo".into()],
            has_read_org: true,
            rate_limits: ["core", "graphql", "search"]
                .into_iter()
                .zip([(4999, 5000), (4990, 5000), (30, 30)])
                .map(|(r, (remaining, limit))| RateSample {
                    resource: r.into(),
                    remaining,
                    limit,
                    reset: 1_700_000_000,
                })
                .collect(),
        }
    );
}

#[tokio::test]
async fn h3_c1_missing_gh_and_logged_out_gh_are_statuses() {
    let st = check_gh(&Failing(|| GhError::GhMissing)).await.unwrap();
    assert!(!st.installed && !st.authenticated && !st.has_read_org);
    assert_eq!(
        (st.user, st.scopes.len(), st.rate_limits.len()),
        (None, 0, 0)
    );
    let st = check_gh(&Failing(|| GhError::NotAuthenticated))
        .await
        .unwrap();
    assert!(st.installed && !st.authenticated && !st.has_read_org);
    assert_eq!(
        (st.user, st.scopes.len(), st.rate_limits.len()),
        (None, 0, 0)
    );
}

// --- H3 clause 2 (#88): missing scopes are reported, never a crash; bad answers are typed errors ---

#[tokio::test]
async fn h3_c2_missing_read_org_is_reported_not_a_crash() {
    for (line, want) in [
        (Some("'repo'"), vec!["repo"]),
        (Some("'repo', 'gist'"), vec!["repo", "gist"]),
        // A look-alike scope is not read:org.
        (Some("'read:org2', 'org'"), vec!["read:org2", "org"]),
        // A truncated quote never counts.
        (Some("'repo', 'read:org"), vec!["repo"]),
        (Some(""), vec![]),
        (None, vec![]),
    ] {
        let c = with("auth_status", &auth_with_scopes(line));
        let st = checked(&c).await.unwrap();
        assert!(!st.has_read_org, "{line:?}");
        assert_eq!(st.scopes, want, "{line:?}");
        // The rest of the status is still reported.
        assert!(st.installed && st.authenticated, "{line:?}");
        assert_eq!(st.user.as_deref(), Some("octocat"));
        assert_eq!(st.rate_limits.len(), 3);
    }
}

#[tokio::test]
async fn h3_c2_bad_viewer_or_rate_limit_answers_are_typed_parse_errors() {
    let cases = [
        ("viewer", "{}"),
        ("viewer", r#"{"login": ""}"#),
        ("viewer", r#"{"login": 7}"#),
        ("viewer", "not json"),
        ("rate_limit", "{}"),
        ("rate_limit", r#"{"resources": {"core": {}}}"#),
        (
            "rate_limit",
            r#"{"resources": {"core": {"limit": -1, "remaining": 1, "reset": 1}}}"#,
        ),
        ("rate_limit", "[1, 2"),
    ];
    for (key, body) in cases {
        let got = checked(&with(key, body)).await;
        assert!(
            matches!(got, Err(GhError::Parse(_))),
            "{key}: {body}: {got:?}"
        );
    }
    // A fixture that is missing entirely is typed too.
    let mut c = fixture();
    c.files.remove("rate_limit");
    assert!(matches!(checked(&c).await, Err(GhError::Parse(_))));
}

#[tokio::test]
async fn h3_c2_other_gh_failures_pass_through_typed() {
    let cases: [fn() -> GhError; 4] = [
        || GhError::Network("down".into()),
        || GhError::RateLimited { reset: 5 },
        || GhError::GraphQl(vec!["x".into()]),
        || GhError::Forbidden("nope".into()),
    ];
    for mk in cases {
        assert_eq!(checked(&Failing(mk)).await, Err(mk()));
    }
}
