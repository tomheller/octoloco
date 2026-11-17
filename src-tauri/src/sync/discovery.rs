//! Discovery loop (S5, S6, S7): for every enabled org, run the three
//! searches through `gh::discovery::discover_org` and upsert the result via
//! `Db::upsert_discovery`. Orgs are independent: one org's gh or DB error is
//! reported in its outcome and the loop moves on to the next org.
//!
//! Read-only against GitHub (only `GhClient::graphql` search calls), no
//! shell strings, and nothing here logs.

use std::collections::{HashMap, HashSet};

use rusqlite::params;

use crate::db::discovery::{DiscoveryBatch, LabelRow, ParticipantRow, PrRow, RepoRow, UserRole};
use crate::db::{Db, DbError};
use crate::gh::client::GhClient;
use crate::gh::discovery::{DiscoveredPr, OrgDiscovery, PrState, Reviewer, discover_org};
use crate::gh::error::GhError;

/// An org row selected for sync.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnabledOrg {
    pub id: i64,
    pub login: String,
}

/// Why one org's discovery failed.
#[derive(Debug, thiserror::Error)]
pub enum OrgSyncError {
    #[error(transparent)]
    Gh(#[from] GhError),
    #[error(transparent)]
    Db(#[from] DbError),
    /// A discovered PR came without GitHub node ids; the org is not written.
    #[error("no GitHub node id for {pr}")]
    MissingNodeId { pr: String },
}

/// Result of one org's pass: how many distinct PRs were stored, or why not.
#[derive(Debug)]
pub struct OrgOutcome {
    pub org: EnabledOrg,
    pub result: Result<usize, OrgSyncError>,
}

/// S5: the orgs to sync are exactly those with `org.enabled` set.
pub fn enabled_orgs(db: &Db) -> Result<Vec<EnabledOrg>, DbError> {
    db.read(|c| {
        let mut stmt = c.prepare("SELECT id, login FROM org WHERE enabled = 1 ORDER BY id")?;
        let rows = stmt.query_map(params![], |r| {
            Ok(EnabledOrg {
                id: r.get(0)?,
                login: r.get(1)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
}

/// GitHub GraphQL node ids for one discovered PR and its repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeIds {
    pub pr: String,
    pub repo: String,
}

/// Where discovery gets real GitHub node ids from. Keys are never derived
/// or invented here: a PR with no ids fails its org's pass.
///
/// Interim: `gh::discovery::DiscoveredPr` does not carry node ids yet (the
/// search template fetches no `id`; a gh-lane item adds them). Until then
/// the production source is `NotYetCarried`, which knows none, so any org
/// with PRs reports `OrgSyncError::MissingNodeId` and nothing is written
/// for it. Once `DiscoveredPr` carries `id`/`repository.id`, a source that
/// returns them replaces `NotYetCarried` and this loop is unchanged.
pub trait NodeIdSource {
    fn ids(&self, pr: &DiscoveredPr) -> Option<NodeIds>;
}

/// The interim production source: no node ids are available yet.
pub struct NotYetCarried;

impl NodeIdSource for NotYetCarried {
    fn ids(&self, _pr: &DiscoveredPr) -> Option<NodeIds> {
        None
    }
}

fn state_str(s: &PrState) -> &'static str {
    match s {
        PrState::Open => "OPEN",
        PrState::Closed => "CLOSED",
        PrState::Merged => "MERGED",
    }
}

fn pr_row(p: &DiscoveredPr, ids: &NodeIds) -> PrRow {
    let mut participants = Vec::new();
    if let Some(a) = &p.author {
        participants.push(ParticipantRow::User {
            login: a.clone(),
            role: UserRole::Author,
        });
    }
    for r in &p.review_requests {
        participants.push(match r {
            Reviewer::User { login } => ParticipantRow::User {
                login: login.clone(),
                role: UserRole::ReviewRequested,
            },
            Reviewer::Team { org, slug } => ParticipantRow::TeamReviewRequest {
                org: org.clone(),
                slug: slug.clone(),
            },
        });
    }
    PrRow {
        node_id: ids.pr.clone(),
        repo_node_id: ids.repo.clone(),
        number: p.number as i64,
        title: p.title.clone(),
        body: None,
        url: p.url.clone(),
        author_login: p.author.clone(),
        state: state_str(&p.state).to_string(),
        is_draft: p.is_draft,
        head_ref: None,
        head_sha: None,
        base_ref: None,
        review_decision: None,
        mergeable: None,
        merge_state_status: None,
        ci_state: None,
        additions: None,
        deletions: None,
        changed_files: None,
        created_at: p.created_at.clone(),
        remote_updated_at: p.updated_at.clone(),
        closed_at: None,
        merged_at: None,
        participants,
        labels: p
            .labels
            .iter()
            .map(|l| LabelRow {
                name: l.name.clone(),
                color: Some(l.color.clone()),
            })
            .collect(),
    }
}

/// Adds the participants and labels of a later copy of the same PR that the
/// stored row lacks, so the stored set is the union over every search that
/// found the PR, whichever search came first.
fn union_into(row: &mut PrRow, other: PrRow) {
    for p in other.participants {
        if !row.participants.contains(&p) {
            row.participants.push(p);
        }
    }
    for l in other.labels {
        if !row.labels.iter().any(|x| x.name == l.name) {
            row.labels.push(l);
        }
    }
}

/// Merges the three searches into one batch: each PR and repo once, keyed
/// by node id. A PR found by several searches gets the union of their
/// participants (roles, team requests) and labels. Fails on the first PR
/// without ids, before anything is written.
pub fn to_batch<I: NodeIdSource>(
    d: &OrgDiscovery,
    ids: &I,
) -> Result<DiscoveryBatch, OrgSyncError> {
    let mut batch = DiscoveryBatch::default();
    let mut pr_index: HashMap<String, usize> = HashMap::new();
    let mut seen_repos = HashSet::new();
    for p in d
        .involves
        .iter()
        .chain(&d.review_requested)
        .chain(&d.author)
    {
        let id = ids.ids(p).ok_or_else(|| OrgSyncError::MissingNodeId {
            pr: format!("{}/{}#{}", p.repo_owner, p.repo_name, p.number),
        })?;
        if let Some(&i) = pr_index.get(&id.pr) {
            union_into(&mut batch.prs[i], pr_row(p, &id));
            continue;
        }
        pr_index.insert(id.pr.clone(), batch.prs.len());
        if seen_repos.insert(id.repo.clone()) {
            batch.repos.push(RepoRow {
                node_id: id.repo.clone(),
                name: p.repo_name.clone(),
                full_name: format!("{}/{}", p.repo_owner, p.repo_name),
                default_branch: None,
                is_archived: false,
            });
        }
        batch.prs.push(pr_row(p, &id));
    }
    Ok(batch)
}

async fn sync_org<C: GhClient, I: NodeIdSource>(
    c: &C,
    ids: &I,
    db: &Db,
    org: &EnabledOrg,
) -> Result<usize, OrgSyncError> {
    let found = discover_org(c, &org.login).await?;
    let batch = to_batch(&found, ids)?;
    db.upsert_discovery(org.id, &batch)?;
    Ok(batch.prs.len())
}

/// Runs discovery for every enabled org, in id order. Each org is fetched
/// in full before anything is written, and written in one transaction, so a
/// failure leaves that org's previous data and every other org's data as is.
pub async fn discover_enabled<C: GhClient, I: NodeIdSource>(
    c: &C,
    ids: &I,
    db: &Db,
) -> Result<Vec<OrgOutcome>, DbError> {
    let mut out = Vec::new();
    for org in enabled_orgs(db)? {
        let result = sync_org(c, ids, db, &org).await;
        out.push(OrgOutcome { org, result });
    }
    Ok(out)
}
