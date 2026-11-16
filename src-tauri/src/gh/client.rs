//! `GhClient`: a real impl that spawns gh and a fixture impl for tests.

use super::{error::GhError, runner};
use serde_json::Value;
use std::collections::HashMap;

#[allow(async_fn_in_trait)]
pub trait GhClient {
    async fn auth_status(&self) -> Result<String, GhError>;
    async fn viewer(&self) -> Result<Value, GhError>;
    async fn graphql(&self, query: &str, vars: &[(&str, &str)]) -> Result<Value, GhError>;
    async fn rate_limit(&self) -> Result<Value, GhError>;
    async fn my_teams(&self) -> Result<Value, GhError>;
}

fn parse(s: &str) -> Result<Value, GhError> {
    serde_json::from_str(s).map_err(|e| GhError::Parse(e.to_string()))
}

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

pub struct RealGhClient;

impl GhClient for RealGhClient {
    async fn auth_status(&self) -> Result<String, GhError> {
        runner::run(&args(&["auth", "status"])).await
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        parse(&runner::run(&args(&["api", "user"])).await?)
    }
    async fn graphql(&self, query: &str, vars: &[(&str, &str)]) -> Result<Value, GhError> {
        let mut a = args(&["api", "graphql", "-f"]);
        a.push(format!("query={query}"));
        for (k, v) in vars {
            a.push("-F".into());
            a.push(format!("{k}={v}"));
        }
        let v = parse(&runner::run(&a).await?)?;
        match v.get("errors").and_then(Value::as_array) {
            Some(errs) => Err(GhError::GraphQl(
                errs.iter().map(|e| e.to_string()).collect(),
            )),
            None => Ok(v),
        }
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        parse(&runner::run(&args(&["api", "rate_limit"])).await?)
    }
    async fn my_teams(&self) -> Result<Value, GhError> {
        parse(&runner::run(&args(&["api", "user/teams"])).await?)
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
    async fn my_teams(&self) -> Result<Value, GhError> {
        parse(&self.get("my_teams")?)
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
