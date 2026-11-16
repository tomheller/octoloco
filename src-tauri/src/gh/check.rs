//! Auth/scopes check, rate-limit samples and team parsing. Plain async
//! functions over `GhClient`; the app lane exposes them later (item #11).

use super::{
    client::{GhClient, TEAMS_PAGE_SIZE},
    error::GhError,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct RateSample {
    pub resource: String,
    pub remaining: u32,
    pub limit: u32,
    pub reset: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct MyTeam {
    pub org_login: String,
    pub team_slug: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct GhStatus {
    pub installed: bool,
    pub authenticated: bool,
    pub user: Option<String>,
    pub scopes: Vec<String>,
    pub has_read_org: bool,
    pub rate_limits: Vec<RateSample>,
}

/// What the data lane must persist (my_team, rate_limit_log). Implemented
/// by the db layer; tests use an in-memory fake.
pub trait GhCache {
    fn replace_my_teams(&mut self, teams: &[MyTeam]);
    fn log_rate_limits(&mut self, samples: &[RateSample]);
}

/// Safety cap on team pagination (50 x 100 teams).
pub(crate) const MAX_TEAM_PAGES: u32 = 50;

fn parse_err(what: &str) -> GhError {
    GhError::Parse(format!("missing {what}"))
}

/// Pulls scope names from the `Token scopes:` line. The token itself is
/// never read: only the scope line is looked at.
pub fn parse_scopes(auth_status: &str) -> Vec<String> {
    let Some(line) = auth_status.lines().find(|l| l.contains("Token scopes:")) else {
        return Vec::new();
    };
    // An unterminated quote (odd number of quotes) drops the dangling
    // segment, so a truncated `'read:org` never counts as read:org.
    let mut parts: Vec<&str> = line.split('\'').collect();
    if parts.len().is_multiple_of(2) {
        parts.pop();
    }
    parts
        .into_iter()
        .skip(1)
        .step_by(2)
        .filter(|x| !x.is_empty())
        .map(String::from)
        .collect()
}

pub fn parse_rate_limits(v: &Value) -> Result<Vec<RateSample>, GhError> {
    let res = v.get("resources").ok_or_else(|| parse_err("resources"))?;
    let num = |r: &Value, k: &str| {
        r.get(k)
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| parse_err(k))
    };
    ["core", "graphql", "search"]
        .iter()
        .map(|name| {
            let r = res.get(*name).ok_or_else(|| parse_err(name))?;
            Ok(RateSample {
                resource: name.to_string(),
                remaining: num(r, "remaining")?,
                limit: num(r, "limit")?,
                reset: num(r, "reset")?,
            })
        })
        .collect()
}

/// Trims a name, then rejects empty results and control characters.
fn clean_name(s: &str) -> Option<String> {
    let t = s.trim();
    (!t.is_empty() && !t.chars().any(char::is_control)).then(|| t.to_string())
}

pub fn parse_teams(v: &Value) -> Result<Vec<MyTeam>, GhError> {
    let arr = v.as_array().ok_or_else(|| parse_err("team array"))?;
    arr.iter()
        .map(|t| {
            let slug = t.get("slug").and_then(Value::as_str).and_then(clean_name);
            let org = t
                .pointer("/organization/login")
                .and_then(Value::as_str)
                .and_then(clean_name);
            match (org, slug) {
                (Some(o), Some(s)) => Ok(MyTeam {
                    org_login: o,
                    team_slug: s,
                }),
                _ => Err(parse_err("team slug or org")),
            }
        })
        .collect()
}

/// Reports installed, authenticated, user, scopes and rate limits.
/// A missing or logged-out gh is a status, not an error; other failures
/// are returned as `GhError`.
pub async fn check_gh<C: GhClient>(c: &C) -> Result<GhStatus, GhError> {
    let mut st = GhStatus {
        installed: true,
        authenticated: true,
        user: None,
        scopes: Vec::new(),
        has_read_org: false,
        rate_limits: Vec::new(),
    };
    match c.auth_status().await {
        Ok(text) => st.scopes = parse_scopes(&text),
        Err(GhError::GhMissing) => {
            st.installed = false;
            st.authenticated = false;
            return Ok(st);
        }
        Err(GhError::NotAuthenticated) => {
            st.authenticated = false;
            return Ok(st);
        }
        Err(e) => return Err(e),
    }
    st.has_read_org = st.scopes.iter().any(|s| s == "read:org");
    let viewer = c.viewer().await?;
    let login = viewer
        .get("login")
        .and_then(Value::as_str)
        .and_then(clean_name);
    st.user = Some(login.ok_or_else(|| parse_err("viewer login"))?);
    st.rate_limits = parse_rate_limits(&c.rate_limit().await?)?;
    Ok(st)
}

/// Fetch my teams and hand them to the cache.
pub async fn refresh_my_teams<C: GhClient, K: GhCache>(
    c: &C,
    k: &mut K,
) -> Result<Vec<MyTeam>, GhError> {
    // Fetch every page first; nothing is cached unless all pages parse.
    let mut teams = Vec::new();
    for page in 1..=MAX_TEAM_PAGES {
        let batch = parse_teams(&c.my_teams(page).await?)?;
        let full = batch.len() >= TEAMS_PAGE_SIZE;
        teams.extend(batch);
        if !full {
            k.replace_my_teams(&teams);
            return Ok(teams);
        }
    }
    Err(GhError::Parse("too many team pages".into()))
}

/// Sample rate limits and hand them to the cache.
pub async fn sample_rate_limits<C: GhClient, K: GhCache>(
    c: &C,
    k: &mut K,
) -> Result<Vec<RateSample>, GhError> {
    let samples = parse_rate_limits(&c.rate_limit().await?)?;
    k.log_rate_limits(&samples);
    Ok(samples)
}
