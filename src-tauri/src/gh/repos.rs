//! Repo catalog: every repository of an org, not only those with open PRs, so
//! the Repos view can offer a Clone button for each. One fixed read-only
//! GraphQL template, cursor-paginated like discovery; only the org login and
//! the server's own cursor vary, both validated before they reach `gh`.

use super::{
    client::GhClient,
    discovery::{cursor_ok, login_ok},
    error::GhError,
};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;

/// Repos per page (GitHub's maximum for connections).
pub const REPOS_PAGE_SIZE: usize = 100;
/// Safety cap: 50 pages of 100 repos.
pub const MAX_REPO_PAGES: usize = 50;

pub const REPOS_QUERY: &str = "query($org: String!, $after: String) { \
repositoryOwner(login: $org) { \
repositories(first: 100, after: $after, ownerAffiliations: OWNER, orderBy: {field: NAME, direction: ASC}) { \
pageInfo { hasNextPage endCursor } \
nodes { id name isArchived pushedAt defaultBranchRef { name } owner { login } } \
} } }";

/// The repos the signed-in account recently contributed to; ids only.
pub const CONTRIBUTED_QUERY: &str = "query($after: String) { viewer { \
repositoriesContributedTo(first: 100, after: $after, includeUserRepositories: true, \
contributionTypes: [COMMIT, PULL_REQUEST, PULL_REQUEST_REVIEW, ISSUE]) { \
pageInfo { hasNextPage endCursor } nodes { id } } } }";

/// One repository of the org.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogRepo {
    pub node_id: String,
    pub owner: String,
    pub name: String,
    pub default_branch: Option<String>,
    pub is_archived: bool,
    pub pushed_at: Option<String>,
}

#[derive(Deserialize)]
struct Envelope {
    data: Data,
}
#[derive(Deserialize)]
struct Data {
    #[serde(rename = "repositoryOwner")]
    owner: Org,
}
#[derive(Deserialize)]
struct Org {
    repositories: Conn,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Conn {
    page_info: PageInfo,
    nodes: Vec<Option<Node>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    has_next_page: bool,
    end_cursor: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Node {
    id: String,
    name: String,
    is_archived: bool,
    pushed_at: Option<String>,
    default_branch_ref: Option<Branch>,
    owner: Owner,
}
#[derive(Deserialize)]
struct Branch {
    name: String,
}
#[derive(Deserialize)]
struct Owner {
    login: String,
}

/// One parsed page and the cursor of the next, if any.
pub struct RepoPage {
    pub repos: Vec<CatalogRepo>,
    pub next: Option<String>,
}

pub fn parse_page(v: &Value) -> Result<RepoPage, GhError> {
    let env = Envelope::deserialize(v).map_err(|e| GhError::Parse(e.to_string()))?;
    let c = env.data.owner.repositories;
    let next = match (c.page_info.has_next_page, c.page_info.end_cursor) {
        (false, _) => None,
        (true, Some(cur)) if cursor_ok(&cur) => Some(cur),
        (true, _) => {
            return Err(GhError::Parse(
                "page claims more but has no usable cursor".into(),
            ));
        }
    };
    let mut repos = Vec::new();
    for n in c.nodes.into_iter().flatten() {
        if n.id.is_empty() || n.name.is_empty() || !login_ok(&n.owner.login) {
            return Err(GhError::Parse(
                "repo without an id, name or valid owner".into(),
            ));
        }
        repos.push(CatalogRepo {
            node_id: n.id,
            owner: n.owner.login,
            name: n.name,
            default_branch: n.default_branch_ref.map(|b| b.name),
            is_archived: n.is_archived,
            pushed_at: n.pushed_at,
        });
    }
    Ok(RepoPage { repos, next })
}

/// Every repo of `org`, to the last page.
pub async fn org_repos<C: GhClient>(c: &C, org: &str) -> Result<Vec<CatalogRepo>, GhError> {
    if !login_ok(org) {
        return Err(GhError::Forbidden("org is not a valid GitHub login".into()));
    }
    let mut out = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_REPO_PAGES {
        let mut vars = vec![("org", org)];
        if let Some(a) = after.as_deref() {
            vars.push(("after", a));
        }
        let page = parse_page(&c.graphql(REPOS_QUERY, &vars).await?)?;
        out.extend(page.repos);
        match page.next {
            None => return Ok(out),
            Some(n) if after.as_deref() == Some(n.as_str()) => {
                return Err(GhError::Parse("page cursor did not advance".into()));
            }
            Some(n) => after = Some(n),
        }
    }
    Err(GhError::Parse(format!(
        "repo list exceeded {MAX_REPO_PAGES} pages"
    )))
}

#[derive(Deserialize)]
struct ContribEnvelope {
    data: ContribData,
}
#[derive(Deserialize)]
struct ContribData {
    viewer: ContribViewer,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ContribViewer {
    repositories_contributed_to: ContribConn,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ContribConn {
    page_info: PageInfo,
    nodes: Vec<Option<ContribNode>>,
}
#[derive(Deserialize)]
struct ContribNode {
    id: String,
}

/// Node ids of the repos the client's account recently contributed to.
pub async fn contributed_repos<C: GhClient>(c: &C) -> Result<HashSet<String>, GhError> {
    let mut out = HashSet::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_REPO_PAGES {
        let vars: Vec<(&str, &str)> = after.as_deref().map(|a| ("after", a)).into_iter().collect();
        let v = c.graphql(CONTRIBUTED_QUERY, &vars).await?;
        let conn = ContribEnvelope::deserialize(&v)
            .map_err(|e| GhError::Parse(e.to_string()))?
            .data
            .viewer
            .repositories_contributed_to;
        out.extend(conn.nodes.into_iter().flatten().map(|n| n.id));
        match (conn.page_info.has_next_page, conn.page_info.end_cursor) {
            (false, _) => return Ok(out),
            (true, Some(n)) if cursor_ok(&n) && after.as_deref() != Some(n.as_str()) => {
                after = Some(n);
            }
            (true, _) => return Err(GhError::Parse("page cursor did not advance".into())),
        }
    }
    Err(GhError::Parse(format!(
        "contributed list exceeded {MAX_REPO_PAGES} pages"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn page(nodes: Value, more: bool, cur: Option<&str>) -> Value {
        json!({"data": {"repositoryOwner": {"repositories": {
            "pageInfo": {"hasNextPage": more, "endCursor": cur}, "nodes": nodes}}}})
    }

    #[test]
    fn parses_repos_with_and_without_a_default_branch() {
        let v = page(
            json!([
                {"id": "R_1", "name": "api", "isArchived": false, "defaultBranchRef": {"name": "main"}, "owner": {"login": "acme"}},
                {"id": "R_2", "name": "empty", "isArchived": true, "defaultBranchRef": null, "owner": {"login": "acme"}},
                null
            ]),
            false,
            None,
        );
        let p = parse_page(&v).unwrap();
        assert_eq!(p.repos.len(), 2);
        assert_eq!(p.repos[0].default_branch.as_deref(), Some("main"));
        assert!(p.repos[1].is_archived && p.repos[1].default_branch.is_none());
        assert!(p.next.is_none());
    }

    #[test]
    fn refuses_a_bad_owner_and_an_unusable_cursor() {
        let bad = page(
            json!([{"id": "R", "name": "x", "isArchived": false, "defaultBranchRef": null, "owner": {"login": "a b"}}]),
            false,
            None,
        );
        assert!(parse_page(&bad).is_err());
        assert!(parse_page(&page(json!([]), true, Some("-5"))).is_err());
        assert!(parse_page(&page(json!([]), true, None)).is_err());
    }

    #[test]
    fn the_query_is_read_only() {
        assert!(!REPOS_QUERY.to_ascii_lowercase().contains("mutation"));
        assert!(!CONTRIBUTED_QUERY.to_ascii_lowercase().contains("mutation"));
        let args = crate::gh::client::graphql_args(CONTRIBUTED_QUERY, &[]);
        crate::gh::allowlist::check(&args).unwrap();
        let args = crate::gh::client::graphql_args(REPOS_QUERY, &[("org", "acme")]);
        crate::gh::allowlist::check(&args).unwrap();
    }
}
