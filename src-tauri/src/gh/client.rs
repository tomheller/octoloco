//! `GhClient`: a real impl that spawns gh and a fixture impl for tests.

use super::{
    error::GhError,
    orgs::{self, OrgsClient},
    review_write::ReviewMutation,
    runner,
};
use serde_json::Value;
use std::{collections::HashMap, ffi::OsString};

/// Teams requested per page (GitHub's maximum).
pub const TEAMS_PAGE_SIZE: usize = 100;

#[allow(async_fn_in_trait)]
pub trait GhClient {
    async fn auth_status(&self) -> Result<String, GhError>;
    async fn viewer(&self) -> Result<Value, GhError>;
    async fn graphql(&self, query: &str, vars: &[(&str, &str)]) -> Result<Value, GhError>;
    /// Like `graphql`, but a response carrying an `errors` array is returned
    /// whole (data and errors) for the caller to classify, so per-node
    /// errors next to partial data do not fail the call. Clients that
    /// already return the raw body need not override it.
    async fn graphql_partial(&self, query: &str, vars: &[(&str, &str)]) -> Result<Value, GhError> {
        self.graphql(query, vars).await
    }
    async fn rate_limit(&self) -> Result<Value, GhError>;
    /// Runs one review mutation (R5), returning the whole response, errors
    /// included. Only the clients that talk to GitHub can.
    async fn write(&self, _op: &ReviewMutation) -> Result<Value, GhError> {
        Err(GhError::Forbidden("this client only reads".into()))
    }
    /// One page (1-based) of `api user/teams`, `TEAMS_PAGE_SIZE` per page.
    async fn my_teams(&self, page: u32) -> Result<Value, GhError>;
}

fn parse(s: &str) -> Result<Value, GhError> {
    serde_json::from_str(s).map_err(|e| GhError::Parse(e.to_string()))
}

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

/// The exact `gh` argument array `RealGhClient::graphql` spawns: the query
/// as one inline `-f` field, each variable as one `-F` field.
pub fn graphql_args(query: &str, vars: &[(&str, &str)]) -> Vec<String> {
    let mut a = args(&["api", "graphql", "-f"]);
    a.push(format!("query={query}"));
    for (k, v) in vars {
        a.push("-F".into());
        a.push(format!("{k}={v}"));
    }
    a
}

/// What `RealGhClient::graphql` does, with the parent environment explicit
/// (tests inject a PATH whose `gh` is a logging fake).
pub(crate) async fn real_graphql(
    query: &str,
    vars: &[(&str, &str)],
    parent: HashMap<OsString, OsString>,
) -> Result<Value, GhError> {
    let v = parse(&runner::run_env(&graphql_args(query, vars), parent).await?)?;
    match v.get("errors").and_then(Value::as_array) {
        Some(errs) => Err(GhError::GraphQl(
            errs.iter().map(|e| e.to_string()).collect(),
        )),
        None => Ok(v),
    }
}

/// What `RealGhClient::graphql_partial` does, with the parent environment
/// explicit: the same allow-list, pin and environment policy, but a GraphQL
/// error body (gh exits non-zero on one) comes back as a value, untouched.
pub(crate) async fn real_graphql_partial(
    query: &str,
    vars: &[(&str, &str)],
    parent: HashMap<OsString, OsString>,
) -> Result<Value, GhError> {
    parse(&runner::run_env_graphql_body(&graphql_args(query, vars), parent).await?)
}

/// One review mutation, with the parent environment explicit.
pub(crate) async fn real_write(
    op: &ReviewMutation,
    parent: HashMap<OsString, OsString>,
) -> Result<Value, GhError> {
    parse(&runner::run_write(&op.body(), parent).await?)
}

pub struct RealGhClient;

/// What `RealGhClient::auth_status` does, with the parent environment
/// explicit (tests inject a PATH whose `gh` is a logging fake).
pub(crate) async fn real_auth_status(
    parent: HashMap<OsString, OsString>,
) -> Result<String, GhError> {
    runner::run_env(&args(&["auth", "status"]), parent).await
}

/// What `RealGhClient::viewer` does, with the parent environment explicit.
pub(crate) async fn real_viewer(parent: HashMap<OsString, OsString>) -> Result<Value, GhError> {
    parse(&runner::run_env(&args(&["api", "user"]), parent).await?)
}

/// What `RealGhClient::rate_limit` does, with the parent environment explicit.
pub(crate) async fn real_rate_limit(parent: HashMap<OsString, OsString>) -> Result<Value, GhError> {
    parse(&runner::run_env(&args(&["api", "rate_limit"]), parent).await?)
}

/// What `RealGhClient::my_teams` does, with the parent environment explicit.
pub(crate) async fn real_my_teams(
    page: u32,
    parent: HashMap<OsString, OsString>,
) -> Result<Value, GhError> {
    let endpoint = format!("user/teams?per_page={TEAMS_PAGE_SIZE}&page={page}");
    parse(&runner::run_env(&args(&["api", &endpoint]), parent).await?)
}

fn process_env() -> HashMap<OsString, OsString> {
    crate::platform::child_parent_env()
}

impl GhClient for RealGhClient {
    async fn auth_status(&self) -> Result<String, GhError> {
        real_auth_status(process_env()).await
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        real_viewer(process_env()).await
    }
    async fn graphql(&self, query: &str, vars: &[(&str, &str)]) -> Result<Value, GhError> {
        real_graphql(query, vars, process_env()).await
    }
    async fn graphql_partial(&self, query: &str, vars: &[(&str, &str)]) -> Result<Value, GhError> {
        real_graphql_partial(query, vars, process_env()).await
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        real_rate_limit(process_env()).await
    }
    async fn write(&self, op: &ReviewMutation) -> Result<Value, GhError> {
        real_write(op, process_env()).await
    }
    async fn my_teams(&self, page: u32) -> Result<Value, GhError> {
        real_my_teams(page, process_env()).await
    }
}

impl OrgsClient for RealGhClient {
    async fn viewer_orgs_page(&self, page: u32) -> Result<Value, GhError> {
        orgs::run_orgs_page(page).await
    }
}

/// Reads recorded JSON keyed by operation name ("viewer", "rate_limit", ...).
pub struct FixtureGhClient {
    pub files: HashMap<String, String>,
}

impl FixtureGhClient {
    fn get(&self, key: &str) -> Result<String, GhError> {
        self.files
            .get(key)
            .cloned()
            .ok_or_else(|| GhError::Parse(format!("no fixture {key}")))
    }
}

impl GhClient for FixtureGhClient {
    async fn auth_status(&self) -> Result<String, GhError> {
        self.get("auth_status")
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        parse(&self.get("viewer")?)
    }
    async fn graphql(&self, _q: &str, _v: &[(&str, &str)]) -> Result<Value, GhError> {
        parse(&self.get("graphql")?)
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        parse(&self.get("rate_limit")?)
    }
    async fn my_teams(&self, page: u32) -> Result<Value, GhError> {
        // Page 1 is "my_teams", later pages "my_teams_2", ...
        let key = if page <= 1 {
            "my_teams".to_string()
        } else {
            format!("my_teams_{page}")
        };
        parse(&self.get(&key)?)
    }
}

impl OrgsClient for FixtureGhClient {
    async fn viewer_orgs_page(&self, page: u32) -> Result<Value, GhError> {
        // Page 1 is "user_orgs", later pages "user_orgs_2", ...
        let key = if page <= 1 {
            "user_orgs".to_string()
        } else {
            format!("user_orgs_{page}")
        };
        parse(&self.get(&key)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> FixtureGhClient {
        let load = |p: &str| std::fs::read_to_string(format!("tests/fixtures/{p}")).unwrap();
        let files = [("viewer", "viewer.json"), ("rate_limit", "rate_limit.json")]
            .into_iter()
            .map(|(k, f)| (k.to_string(), load(f)))
            .collect();
        FixtureGhClient { files }
    }

    #[tokio::test]
    async fn fixture_client_implements_trait() {
        async fn login<C: GhClient>(c: &C) -> Result<Value, GhError> {
            c.viewer().await
        }
        let c = fixture();
        assert_eq!(login(&c).await.unwrap()["login"], "octocat");
        assert_eq!(
            c.rate_limit().await.unwrap()["resources"]["graphql"]["limit"],
            5000
        );
        assert!(matches!(c.auth_status().await, Err(GhError::Parse(_))));
    }
}
