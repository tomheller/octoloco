//! Discovery (S6): three search queries per org (involves, review-requested,
//! author), each cursor-paginated through one fixed GraphQL template. The
//! template is a constant; only the org login and the server's own cursor
//! vary, and both are validated before anything reaches `gh`.

use super::{client::GhClient, detail::bot_login, error::GhError};
use serde::Deserialize;
use serde_json::Value;

/// Results per search page (GitHub's maximum for `search`).
pub const PAGE_SIZE: usize = 50;
/// GitHub search never returns more than 1000 results: 20 pages of 50.
pub const MAX_PAGES: usize = 1000 / PAGE_SIZE;

/// The one GraphQL template discovery sends. Read-only `query`, two
/// variables: `$q` (the search string) and `$after` (the page cursor).
/// `id` and `repository { id }` are the GraphQL node ids the db keys on.
pub const SEARCH_QUERY: &str = "query($q: String!, $after: String) { \
search(type: ISSUE, first: 50, query: $q, after: $after) { \
pageInfo { hasNextPage endCursor } \
nodes { ... on PullRequest { \
id number title url state isDraft headRefName baseRefName createdAt updatedAt \
headRefOid reviewDecision mergeable mergeStateStatus additions deletions \
commits(last: 1) { nodes { commit { statusCheckRollup { state } } } } \
author { __typename login } \
repository { id name isArchived defaultBranchRef { name } owner { login } } \
labels(first: 50) { nodes { name color } } \
reviewRequests(first: 50) { nodes { requestedReviewer { \
__typename ... on User { login } ... on Bot { login } \
... on Mannequin { login } ... on Team { slug organization { login } } \
} } } \
} } } }";

/// The three per-org searches S6 names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchKind {
    Involves,
    ReviewRequested,
    Author,
}

impl SearchKind {
    pub const ALL: [SearchKind; 3] = [
        SearchKind::Involves,
        SearchKind::ReviewRequested,
        SearchKind::Author,
    ];

    fn qualifier(self) -> &'static str {
        match self {
            SearchKind::Involves => "involves:@me",
            SearchKind::ReviewRequested => "review-requested:@me",
            SearchKind::Author => "author:@me",
        }
    }
}

/// A GitHub login: 1-39 ASCII alphanumerics or single inner hyphens.
/// Anything else (spaces, `:`, `@`, quotes, extra qualifiers) is refused so
/// an org name can never add or change a search qualifier.
pub(crate) fn login_ok(s: &str) -> bool {
    (1..=39).contains(&s.len())
        && !s.starts_with('-')
        && !s.ends_with('-')
        && !s.contains("--")
        && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}

/// The search string for one org and kind, e.g.
/// `is:pr is:open org:example-org involves:@me`.
pub fn search_string(org: &str, kind: SearchKind) -> Result<String, GhError> {
    if !login_ok(org) {
        return Err(GhError::Forbidden("org is not a valid GitHub login".into()));
    }
    Ok(format!("is:pr is:open org:{org} {}", kind.qualifier()))
}

/// The pinned cursor alphabet: base64 in both spellings, standard (`+`, `/`)
/// and URL-safe (`-`, `_`). GitHub writes the URL-safe one: which of its bytes
/// show up depends on the last item of the page. `=` is accepted only as
/// trailing padding. Nothing outside this set is ever passed
/// back to gh, so no sign (`-5`), `@file`, whitespace or shell byte can ride
/// a hostile page's `endCursor` into the next call's arguments.
pub const CURSOR_ALPHABET: &[u8; 66] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/-_";
/// Base64 padding byte, legal only at the end of a cursor.
pub const CURSOR_PAD: u8 = b'=';
/// Upper bound on cursor length; real GitHub cursors are a few dozen bytes.
pub const CURSOR_MAX_LEN: usize = 512;

/// Allow-list check: non-empty, bounded, every byte in [`CURSOR_ALPHABET`],
/// at most two `=` and only at the end, and starting with a letter or digit
/// (so no leading `+` or `-`, which gh `-F` would read as a signed number).
fn cursor_in_alphabet(c: &str) -> bool {
    let b = c.as_bytes();
    let body = b
        .iter()
        .rposition(|&x| x != CURSOR_PAD)
        .map_or(0, |i| i + 1);
    let pad = b.len() - body;
    (1..=CURSOR_MAX_LEN).contains(&b.len())
        && body > 0
        && pad <= 2
        && b[0].is_ascii_alphanumeric()
        && b[..body].iter().all(|x| CURSOR_ALPHABET.contains(x))
}

/// gh `-F` types a value that is exactly `true`, `false`, `null` or an
/// integer. Those spellings are inside the base64 alphabet, so this models
/// gh's typing rule on top of the allow-list; it is not the charset guard.
fn gh_would_type(c: &str) -> bool {
    matches!(c, "true" | "false" | "null") || c.bytes().all(|b| b.is_ascii_digit())
}

/// A server cursor is opaque base64; only that shape is passed back.
pub fn cursor_ok(c: &str) -> bool {
    cursor_in_alphabet(c) && !gh_would_type(c)
}

/// Variables for one page: `q`, plus `after` from the second page on.
pub fn page_vars(
    org: &str,
    kind: SearchKind,
    after: Option<&str>,
) -> Result<Vec<(String, String)>, GhError> {
    let mut vars = vec![("q".to_string(), search_string(org, kind)?)];
    if let Some(c) = after {
        if !cursor_ok(c) {
            return Err(GhError::Parse("malformed page cursor".into()));
        }
        vars.push(("after".to_string(), c.to_string()));
    }
    Ok(vars)
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PrState {
    Open,
    Closed,
    Merged,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Label {
    pub name: String,
    pub color: String,
}

/// Who a review was requested from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reviewer {
    User { login: String },
    Team { org: String, slug: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredPr {
    /// The PR's GraphQL node id (e.g. `PR_kwDO...`); never empty.
    pub node_id: String,
    /// The repository's GraphQL node id (e.g. `R_kgDO...`); never empty.
    pub repo_node_id: String,
    pub repo_owner: String,
    pub repo_name: String,
    pub repo_archived: bool,
    pub default_branch: Option<String>,
    pub number: u64,
    pub title: String,
    pub url: String,
    pub state: PrState,
    pub is_draft: bool,
    /// The branch the PR comes from; `None` when its fork was deleted.
    pub head_ref: Option<String>,
    /// The branch the PR merges into.
    pub base_ref: Option<String>,
    /// The head commit, lower case.
    pub head_sha: Option<String>,
    /// `APPROVED`, `CHANGES_REQUESTED` or `REVIEW_REQUIRED`; `None` when the
    /// repo asks for no review and none decides.
    pub review_decision: Option<String>,
    /// `MERGEABLE` or `CONFLICTING`; `None` while GitHub has not worked it out.
    pub mergeable: Option<String>,
    /// e.g. `CLEAN`, `BEHIND`, `BLOCKED`; `None` while unknown.
    pub merge_state_status: Option<String>,
    /// The head commit's check rollup: `SUCCESS`, `FAILURE`, `ERROR` or
    /// `PENDING`; `None` when it has no checks.
    pub ci_state: Option<String>,
    pub additions: Option<u64>,
    pub deletions: Option<u64>,
    /// `None` when the author account was deleted (GitHub's "ghost").
    pub author: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub labels: Vec<Label>,
    pub review_requests: Vec<Reviewer>,
}

/// One parsed search page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchPage {
    pub prs: Vec<DiscoveredPr>,
    /// The cursor for the next page, `None` on the last page.
    pub next: Option<String>,
}

// Wire shapes. Every list entry is non-optional: a null node is a Parse
// error, never silently skipped or a panic.
#[derive(Deserialize)]
struct Envelope {
    data: Data,
}
#[derive(Deserialize)]
struct Data {
    search: Search,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Search {
    page_info: PageInfo,
    nodes: Vec<WirePr>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    has_next_page: bool,
    end_cursor: Option<String>,
}
#[derive(Deserialize)]
struct Login {
    login: String,
}
/// A GraphQL node id: must be present, a string, and non-empty.
fn node_id<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let s = String::deserialize(d)?;
    if s.trim().is_empty() {
        return Err(serde::de::Error::custom("empty node id"));
    }
    Ok(s)
}
#[derive(Deserialize)]
struct WireAuthor {
    #[serde(rename = "__typename", default)]
    typename: Option<String>,
    login: String,
}
#[derive(Deserialize)]
struct WireBranch {
    name: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Repo {
    #[serde(deserialize_with = "node_id")]
    id: String,
    name: String,
    #[serde(default)]
    is_archived: bool,
    /// `None` for an empty repository.
    #[serde(default)]
    default_branch_ref: Option<WireBranch>,
    owner: Login,
}
#[derive(Deserialize)]
struct Nodes<T> {
    nodes: Vec<T>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireRequest {
    /// Nullable upstream (a deleted reviewer); such requests are dropped.
    requested_reviewer: Option<WireReviewer>,
}
#[derive(Deserialize)]
#[serde(tag = "__typename")]
enum WireReviewer {
    User { login: String },
    Bot { login: String },
    Mannequin { login: String },
    Team { slug: String, organization: Login },
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WirePr {
    #[serde(deserialize_with = "node_id")]
    id: String,
    number: u64,
    title: String,
    url: String,
    state: PrState,
    is_draft: bool,
    #[serde(default)]
    head_ref_name: Option<String>,
    #[serde(default)]
    base_ref_name: Option<String>,
    #[serde(default)]
    head_ref_oid: Option<String>,
    #[serde(default)]
    review_decision: Option<String>,
    #[serde(default)]
    mergeable: Option<String>,
    #[serde(default)]
    merge_state_status: Option<String>,
    #[serde(default)]
    additions: Option<u64>,
    #[serde(default)]
    deletions: Option<u64>,
    #[serde(default)]
    commits: Option<Nodes<WirePrCommit>>,
    created_at: String,
    updated_at: String,
    author: Option<WireAuthor>,
    repository: Repo,
    labels: Nodes<Label>,
    review_requests: Nodes<WireRequest>,
}

#[derive(Deserialize)]
struct WirePrCommit {
    commit: WireHeadCommit,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireHeadCommit {
    status_check_rollup: Option<WireRollup>,
}
#[derive(Deserialize)]
struct WireRollup {
    state: String,
}

/// GitHub's `UNKNOWN` means "not worked out yet", not a value to store.
fn known(v: Option<String>) -> Option<String> {
    v.filter(|s| s != "UNKNOWN")
}

impl From<WirePr> for DiscoveredPr {
    fn from(w: WirePr) -> Self {
        let review_requests = w
            .review_requests
            .nodes
            .into_iter()
            .filter_map(|r| r.requested_reviewer)
            .map(|r| match r {
                WireReviewer::User { login } | WireReviewer::Mannequin { login } => {
                    Reviewer::User { login }
                }
                WireReviewer::Bot { login } => Reviewer::User {
                    login: bot_login(login),
                },
                WireReviewer::Team { slug, organization } => Reviewer::Team {
                    org: organization.login,
                    slug,
                },
            })
            .collect();
        let ci_state = w
            .commits
            .and_then(|c| c.nodes.into_iter().next_back())
            .and_then(|c| c.commit.status_check_rollup)
            .map(|r| match r.state.as_str() {
                // A required check that has not reported yet.
                "EXPECTED" => "PENDING".to_string(),
                _ => r.state,
            });
        DiscoveredPr {
            node_id: w.id,
            repo_node_id: w.repository.id,
            repo_owner: w.repository.owner.login,
            repo_name: w.repository.name,
            repo_archived: w.repository.is_archived,
            default_branch: w.repository.default_branch_ref.map(|b| b.name),
            number: w.number,
            title: w.title,
            url: w.url,
            state: w.state,
            is_draft: w.is_draft,
            head_ref: w.head_ref_name,
            base_ref: w.base_ref_name,
            head_sha: w.head_ref_oid.map(|s| s.to_ascii_lowercase()),
            review_decision: w.review_decision,
            mergeable: known(w.mergeable),
            merge_state_status: known(w.merge_state_status),
            ci_state,
            additions: w.additions,
            deletions: w.deletions,
            author: w.author.map(|a| match a.typename.as_deref() {
                Some("Bot") => bot_login(a.login),
                _ => a.login,
            }),
            created_at: w.created_at,
            updated_at: w.updated_at,
            labels: w.labels.nodes,
            review_requests,
        }
    }
}

/// Parse one `gh api graphql` search response into typed PRs. Any wrong
/// shape, null node, or a page that claims more but gives no usable cursor
/// is a `GhError::Parse`.
pub fn parse_page(v: &Value) -> Result<SearchPage, GhError> {
    let env = Envelope::deserialize(v).map_err(|e| GhError::Parse(e.to_string()))?;
    let s = env.data.search;
    let next = match (s.page_info.has_next_page, s.page_info.end_cursor) {
        (false, _) => None,
        (true, Some(c)) if cursor_ok(&c) => Some(c),
        (true, _) => {
            return Err(GhError::Parse(
                "page claims more results but has no usable cursor".into(),
            ));
        }
    };
    Ok(SearchPage {
        prs: s.nodes.into_iter().map(DiscoveredPr::from).collect(),
        next,
    })
}

/// Run one search to its last page.
pub async fn search_all<C: GhClient>(
    c: &C,
    org: &str,
    kind: SearchKind,
) -> Result<Vec<DiscoveredPr>, GhError> {
    let mut out = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let vars = page_vars(org, kind, after.as_deref())?;
        let refs: Vec<(&str, &str)> = vars.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let page = parse_page(&c.graphql(SEARCH_QUERY, &refs).await?)?;
        out.extend(page.prs);
        match page.next {
            None => return Ok(out),
            Some(n) if after.as_deref() == Some(n.as_str()) => {
                return Err(GhError::Parse("page cursor did not advance".into()));
            }
            Some(n) => after = Some(n),
        }
    }
    Err(GhError::Parse(format!("search exceeded {MAX_PAGES} pages")))
}

/// The three S6 searches for one org, in `SearchKind::ALL` order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrgDiscovery {
    pub involves: Vec<DiscoveredPr>,
    pub review_requested: Vec<DiscoveredPr>,
    pub author: Vec<DiscoveredPr>,
}

pub async fn discover_org<C: GhClient>(c: &C, org: &str) -> Result<OrgDiscovery, GhError> {
    Ok(OrgDiscovery {
        involves: search_all(c, org, SearchKind::Involves).await?,
        review_requested: search_all(c, org, SearchKind::ReviewRequested).await?,
        author: search_all(c, org, SearchKind::Author).await?,
    })
}
