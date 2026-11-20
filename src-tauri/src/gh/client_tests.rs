//! H1 (#87): the `GhClient` trait's two implementations. The real one
//! spawns `gh` with an allow-listed argument array (proved with a logging
//! fake `gh` first on an injected PATH, never the network); the fixture one
//! reads the sanitized fixtures and turns anything invalid into a typed
//! `GhError`.

use super::{
    allowlist,
    client::{self, FixtureGhClient, GhClient, TEAMS_PAGE_SIZE},
    error::GhError,
    runner::PINNED_HOST,
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    ffi::OsString,
    path::{Path, PathBuf},
};

/// A fake token and a dead proxy: anything that escaped to the network
/// would fail, never reach GitHub.
const FAKE_TOKEN: &str = "FAKE_TOKEN_NOT_REAL_0000";
const DEAD_PROXY: &str = "http://127.0.0.1:9";

/// A fake `gh` first on an injected PATH: it appends every argv (one arg
/// per line, then `--END--`) to `calls.log`, prints `out.txt` on stdout and
/// `err.txt` on stderr, and exits with the given code.
struct FakeGh {
    dir: PathBuf,
}

impl FakeGh {
    fn new(tag: &str, stdout: &str, stderr: &str, code: i32) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "octoloco-fake-gh-client-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("out.txt"), stdout).unwrap();
        std::fs::write(dir.join("err.txt"), stderr).unwrap();
        let script = format!(
            "#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\" >> '{d}/calls.log'; done\n\
             printf '%s\\n' --END-- >> '{d}/calls.log'\n\
             cat '{d}/out.txt'\ncat '{d}/err.txt' >&2\nexit {code}\n",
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
    /// Fake token, dead proxy, the fake first on PATH.
    fn env(&self) -> HashMap<OsString, OsString> {
        let path = format!("{}:/usr/bin:/bin", self.dir.display());
        [
            ("PATH", path.as_str()),
            ("GH_TOKEN", FAKE_TOKEN),
            ("HTTPS_PROXY", DEAD_PROXY),
            ("HTTP_PROXY", DEAD_PROXY),
        ]
        .into_iter()
        .map(|(k, v)| (OsString::from(k), OsString::from(v)))
        .collect()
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
}

impl Drop for FakeGh {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// `RealGhClient` with only its parent environment injected: every method
/// is the exact function `RealGhClient` delegates to.
struct EnvClient {
    env: HashMap<OsString, OsString>,
}

impl GhClient for EnvClient {
    async fn auth_status(&self) -> Result<String, GhError> {
        client::real_auth_status(self.env.clone()).await
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        client::real_viewer(self.env.clone()).await
    }
    async fn graphql(&self, q: &str, v: &[(&str, &str)]) -> Result<Value, GhError> {
        client::real_graphql(q, v, self.env.clone()).await
    }
    async fn graphql_partial(&self, q: &str, v: &[(&str, &str)]) -> Result<Value, GhError> {
        client::real_graphql_partial(q, v, self.env.clone()).await
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        client::real_rate_limit(self.env.clone()).await
    }
    async fn my_teams(&self, page: u32) -> Result<Value, GhError> {
        client::real_my_teams(page, self.env.clone()).await
    }
}

fn v(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

fn fixture_text(name: &str) -> String {
    std::fs::read_to_string(format!("tests/fixtures/{name}")).unwrap()
}

/// Every sanitized fixture the `FixtureGhClient` keys map to.
fn fixture_client() -> FixtureGhClient {
    let files = [
        ("auth_status", "auth_status.txt"),
        ("viewer", "viewer.json"),
        ("rate_limit", "rate_limit.json"),
        ("my_teams", "my_teams.json"),
        ("graphql", "detail_batch.json"),
    ]
    .into_iter()
    .map(|(k, f)| (k.to_string(), fixture_text(f)))
    .collect();
    FixtureGhClient { files }
}

/// One operation through the trait, generic over the implementation.
async fn viewer_login<C: GhClient>(c: &C) -> Result<String, GhError> {
    let v = c.viewer().await?;
    v["login"]
        .as_str()
        .map(String::from)
        .ok_or_else(|| GhError::Parse("viewer: no login".into()))
}

// --- H1 clause 1 (#87): one trait, two implementations, both usable through it ---

#[tokio::test]
async fn h1_c1_both_implementations_answer_through_the_trait() {
    let fixture = fixture_client();
    let fake = FakeGh::ok("trait-viewer", &fixture_text("viewer.json"));
    let real = EnvClient { env: fake.env() };
    assert_eq!(viewer_login(&fixture).await, Ok("octocat".into()));
    assert_eq!(viewer_login(&real).await, Ok("octocat".into()));
    assert_eq!(fake.calls().len(), 1, "the real path spawned gh once");
}

// --- H1 clause 2 (#87): the real client spawns gh with an allow-listed, host-pinned argument array, and a refused request never spawns gh ---

#[tokio::test]
async fn h1_c2_real_client_argv_is_exact_pinned_and_allow_listed() {
    let teams2 = format!("user/teams?per_page={TEAMS_PAGE_SIZE}&page=2");
    let query = "query($id0: ID!) { p0: node(id: $id0) { id } }";
    let cases: Vec<(&str, Vec<String>)> = vec![
        ("auth", v(&["auth", "status", "--hostname", PINNED_HOST])),
        ("viewer", v(&["api", "--hostname", PINNED_HOST, "user"])),
        ("rate", v(&["api", "--hostname", PINNED_HOST, "rate_limit"])),
        ("teams", v(&["api", "--hostname", PINNED_HOST, &teams2])),
        (
            "graphql",
            v(&[
                "api",
                "--hostname",
                PINNED_HOST,
                "graphql",
                "-f",
                &format!("query={query}"),
                "-F",
                "id0=PR_kwDOExAmPl4AAAAB0pEn01",
            ]),
        ),
    ];
    for (op, want) in cases {
        let fake = FakeGh::ok(op, "{}");
        let c = EnvClient { env: fake.env() };
        match op {
            "auth" => drop(c.auth_status().await.unwrap()),
            "viewer" => drop(c.viewer().await.unwrap()),
            "rate" => drop(c.rate_limit().await.unwrap()),
            "teams" => drop(c.my_teams(2).await.unwrap()),
            _ => drop(
                c.graphql(query, &[("id0", "PR_kwDOExAmPl4AAAAB0pEn01")])
                    .await
                    .unwrap(),
            ),
        }
        let calls = fake.calls();
        assert_eq!(calls, vec![want.clone()], "{op}");
        // What gh actually received passes the read-only allow-list too.
        assert_eq!(allowlist::check(&calls[0]), Ok(()), "{op}: {calls:?}");
    }
}

#[tokio::test]
async fn h1_c2_refused_requests_never_spawn_gh() {
    let fake = FakeGh::ok("refused", "{}");
    let c = EnvClient { env: fake.env() };
    let mutation = "mutation { addStar(input: {starrableId: \"x\"}) { clientMutationId } }";
    assert!(matches!(
        c.graphql(mutation, &[]).await,
        Err(GhError::Forbidden(_))
    ));
    assert!(matches!(
        c.graphql_partial(mutation, &[]).await,
        Err(GhError::Forbidden(_))
    ));
    assert_eq!(fake.calls(), Vec::<Vec<String>>::new(), "gh was spawned");
}

#[tokio::test]
async fn h1_c2_real_client_failures_are_typed() {
    let errs = json!({"errors": [{"message": "Something went wrong"}]}).to_string();
    let cases: Vec<(&str, &str, &str, i32, GhError)> = vec![
        (
            "unauth",
            "",
            "To get started with GitHub CLI, please run:  gh auth login\n",
            4,
            GhError::NotAuthenticated,
        ),
        (
            "rate",
            "",
            "gh: API rate limit exceeded for user ID 1.\n",
            1,
            GhError::RateLimited { reset: 0 },
        ),
        (
            "garbage",
            "{\"login\": ",
            "",
            0,
            GhError::Parse(String::new()),
        ),
        (
            "gqlerr",
            &errs,
            "",
            0,
            GhError::GraphQl(vec![json!({"message": "Something went wrong"}).to_string()]),
        ),
    ];
    for (tag, out, err, code, want) in cases {
        let fake = FakeGh::new(tag, out, err, code);
        let c = EnvClient { env: fake.env() };
        let got = if tag == "gqlerr" {
            c.graphql("query { viewer { login } }", &[]).await
        } else {
            c.viewer().await
        };
        match (&got, &want) {
            (Err(GhError::Parse(_)), GhError::Parse(_)) => {}
            _ => assert_eq!(got, Err(want), "{tag}"),
        }
    }
    // No gh on PATH at all.
    let empty = std::env::temp_dir().join(format!("octoloco-no-gh-client-{}", std::process::id()));
    std::fs::create_dir_all(&empty).unwrap();
    let env: HashMap<OsString, OsString> =
        [(OsString::from("PATH"), OsString::from(empty.as_os_str()))].into();
    let got = EnvClient { env }.viewer().await;
    let _ = std::fs::remove_dir(&empty);
    assert_eq!(got, Err(GhError::GhMissing));
}

// --- H1 clause 3 (#87): the fixture client reads the sanitized fixtures, and a missing or invalid one is a typed GhError ---

#[tokio::test]
async fn h1_c3_fixture_client_reads_the_sanitized_fixtures() {
    let c = fixture_client();
    assert!(c.auth_status().await.unwrap().contains("octocat"));
    assert_eq!(c.viewer().await.unwrap()["login"], "octocat");
    assert_eq!(
        c.rate_limit().await.unwrap()["resources"]["graphql"]["limit"],
        5000
    );
    let teams = c.my_teams(1).await.unwrap();
    assert!(teams.as_array().is_some_and(|t| !t.is_empty()));
    assert!(c.graphql("q", &[]).await.unwrap()["data"].is_object());
    // The trait's default graphql_partial reads the same fixture.
    assert_eq!(c.graphql_partial("q", &[]).await, c.graphql("q", &[]).await);
}

#[test]
fn h1_c3_fixtures_carry_no_token_or_real_account() {
    let dir = std::fs::read_dir("tests/fixtures").unwrap();
    let mut seen = 0;
    for e in dir {
        let path = e.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap();
        for bad in ["gho_", "ghp_", "ghs_", "ghu_", "github_pat_", "Token: "] {
            assert!(!text.contains(bad), "{}: {bad}", path.display());
        }
        seen += 1;
    }
    assert!(seen >= 5, "fixtures read: {seen}");
}

#[tokio::test]
async fn h1_c3_missing_or_invalid_fixtures_are_typed_parse_errors() {
    let empty = FixtureGhClient {
        files: HashMap::new(),
    };
    assert!(matches!(empty.auth_status().await, Err(GhError::Parse(_))));
    assert!(matches!(empty.viewer().await, Err(GhError::Parse(_))));
    assert!(matches!(empty.rate_limit().await, Err(GhError::Parse(_))));
    assert!(matches!(empty.my_teams(1).await, Err(GhError::Parse(_))));
    assert!(matches!(
        empty.graphql("q", &[]).await,
        Err(GhError::Parse(_))
    ));
    // Page 2 has no fixture even when page 1 does.
    assert!(matches!(
        fixture_client().my_teams(2).await,
        Err(GhError::Parse(_))
    ));
    // Every strict prefix of a real fixture, and non-JSON, is Parse.
    let viewer = fixture_text("viewer.json");
    let viewer = viewer.trim_end();
    let mut bodies: Vec<String> = (0..viewer.len()).map(|n| viewer[..n].to_string()).collect();
    bodies.push("not json".into());
    bodies.push("<html>502 Bad Gateway</html>".into());
    for body in bodies {
        let c = FixtureGhClient {
            files: ["viewer", "rate_limit", "my_teams", "graphql"]
                .into_iter()
                .map(|k| (k.to_string(), body.clone()))
                .collect(),
        };
        assert!(matches!(c.viewer().await, Err(GhError::Parse(_))), "{body}");
        assert!(
            matches!(c.rate_limit().await, Err(GhError::Parse(_))),
            "{body}"
        );
        assert!(
            matches!(c.my_teams(1).await, Err(GhError::Parse(_))),
            "{body}"
        );
        assert!(
            matches!(c.graphql("q", &[]).await, Err(GhError::Parse(_))),
            "{body}"
        );
    }
}
