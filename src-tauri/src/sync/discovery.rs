//! Discovery loop (S5, S6, S7): for every enabled org, run the three
//! searches through `gh::discovery::discover_org` and upsert the result via
//! `Db::upsert_discovery`. Orgs are independent: one org's gh or DB error is
//! reported in its outcome and the loop moves on to the next org.
//!
//! Read-only against GitHub (only `GhClient::graphql` search calls), no
//! shell strings, and nothing here logs.

use std::collections::{HashMap, HashSet};

use rusqlite::params;

use crate::db::discovery::{
    DiscoveryBatch, LabelRow, ParticipantRow, PrRow, RepoRow, UserRole, participant_ok,
};
use crate::db::{Db, DbError};
use crate::gh::checks;
use crate::gh::client::GhClient;
use crate::gh::discovery::{
    DiscoveredPr, MAX_PAGES, OrgDiscovery, PrState, Reviewer, SEARCH_QUERY, SearchKind, cursor_ok,
    parse_page, search_string,
};
use crate::gh::error::GhError;

/// An org row selected for sync (S5). Only the sync module builds one, and
/// only from a single `org` row with `enabled = 1`, so holding one means the
/// org is enabled and `id` and `login` name the same row. Outside this
/// module a struct literal does not compile. The literal below names every
/// field, so it is refused for privacy, not for a missing field: the
/// `_sealed` field is private (E0451) and so is its type `Sealed`; it
/// compiles only if both are made public.
///
/// ```compile_fail,E0451
/// let _ = octoloco_lib::sync::discovery::EnabledOrg {
///     id: 2,
///     login: "beta".into(),
///     _sealed: unreachable!(),
/// };
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnabledOrg {
    pub id: i64,
    pub login: String,
    _sealed: Sealed,
}

/// Private field type: keeps `EnabledOrg` literals inside this module.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Sealed;

impl EnabledOrg {
    /// The enabled org whose row has this `id` and this `login`; `None` when
    /// no such row exists, it is disabled, or the id and login disagree.
    pub fn lookup(db: &Db, id: i64, login: &str) -> Result<Option<EnabledOrg>, DbError> {
        Ok(enabled_orgs(db)?
            .into_iter()
            .find(|o| o.id == id && o.login == login))
    }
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
                _sealed: Sealed,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
}

/// A repo full name safe to put in a `-repo:` qualifier: `owner/name`, each
/// part ASCII alphanumerics, `-`, `_` or `.`, so it cannot add a qualifier.
fn repo_name_ok(s: &str) -> bool {
    let part = |p: &str| {
        !p.is_empty()
            && p.bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
    };
    s.split_once('/').is_some_and(|(o, n)| part(o) && part(n))
}

/// The discovery search string for one org and kind (S16): the plain search
/// plus one `-repo:owner/name` qualifier per ignored repo. An empty ignore
/// list gives exactly the plain search.
pub fn discovery_query(org: &str, kind: SearchKind, ignored: &[String]) -> Result<String, GhError> {
    let mut q = search_string(org, kind)?;
    for r in ignored {
        if !repo_name_ok(r) {
            return Err(GhError::Forbidden(
                "ignored repo is not a valid name".into(),
            ));
        }
        q.push_str(" -repo:");
        q.push_str(r);
    }
    Ok(q)
}

/// Full names of the org's repos the user ignored.
fn ignored_repos(db: &Db, org_id: i64) -> Result<Vec<String>, DbError> {
    db.read(|c| {
        let mut stmt = c.prepare(
            "SELECT full_name FROM repo WHERE org_id = ?1 AND is_ignored = 1 ORDER BY full_name",
        )?;
        let rows = stmt.query_map(params![org_id], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
}

async fn search_ignoring<C: GhClient>(
    c: &C,
    org: &str,
    kind: SearchKind,
    ignored: &[String],
) -> Result<Vec<DiscoveredPr>, GhError> {
    let q = discovery_query(org, kind, ignored)?;
    let mut out = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let mut vars = vec![("q", q.as_str())];
        if let Some(a) = after.as_deref() {
            if !cursor_ok(a) {
                return Err(GhError::Parse("malformed page cursor".into()));
            }
            vars.push(("after", a));
        }
        let page = parse_page(&c.graphql(SEARCH_QUERY, &vars).await?)?;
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

/// The three searches for one org, each excluding the ignored repos.
async fn discover_ignoring<C: GhClient>(
    c: &C,
    org: &str,
    ignored: &[String],
) -> Result<OrgDiscovery, GhError> {
    Ok(OrgDiscovery {
        involves: search_ignoring(c, org, SearchKind::Involves, ignored).await?,
        review_requested: search_ignoring(c, org, SearchKind::ReviewRequested, ignored).await?,
        author: search_ignoring(c, org, SearchKind::Author, ignored).await?,
    })
}

/// GitHub GraphQL node ids for one discovered PR and its repository.
#[derive(Debug, Clone, PartialEq, Eq)]
struct NodeIds {
    pr: String,
    repo: String,
}

/// The PR's own node ids as GitHub sent them (`DiscoveredPr::node_id`,
/// `repo_node_id`). Keys are never derived or invented: a blank id fails
/// its org's pass before anything is written.
fn node_ids(p: &DiscoveredPr) -> Option<NodeIds> {
    let ok = |s: &str| !s.trim().is_empty();
    (ok(&p.node_id) && ok(&p.repo_node_id)).then(|| NodeIds {
        pr: p.node_id.clone(),
        repo: p.repo_node_id.clone(),
    })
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
    // An account name outside the allow-list (a legacy login, an enterprise
    // team) is left out: refusing it would fail the whole org on every sync.
    participants.retain(participant_ok);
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
        head_ref: p.head_ref.clone(),
        head_sha: p.head_sha.clone(),
        base_ref: p.base_ref.clone(),
        review_decision: p.review_decision.clone(),
        mergeable: p.mergeable.clone(),
        merge_state_status: p.merge_state_status.clone(),
        ci_state: p.ci_state.clone(),
        additions: p.additions.and_then(|n| i64::try_from(n).ok()),
        deletions: p.deletions.and_then(|n| i64::try_from(n).ok()),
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
pub fn to_batch(d: &OrgDiscovery) -> Result<DiscoveryBatch, OrgSyncError> {
    let mut batch = DiscoveryBatch::default();
    let mut pr_index: HashMap<String, usize> = HashMap::new();
    let mut seen_repos = HashSet::new();
    for p in d
        .involves
        .iter()
        .chain(&d.review_requested)
        .chain(&d.author)
    {
        let id = node_ids(p).ok_or_else(|| OrgSyncError::MissingNodeId {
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
                default_branch: p.default_branch.clone(),
                is_archived: p.repo_archived,
            });
        }
        batch.prs.push(pr_row(p, &id));
    }
    Ok(batch)
}

/// S25: for PRs GitHub reports as red, the CI state is worked out again from
/// the checks the user has not ignored. A failed lookup keeps GitHub's answer:
/// it never fails the PR sync.
async fn leave_out_ignored_checks<C: GhClient>(
    c: &C,
    db: &Db,
    batch: &mut DiscoveryBatch,
) -> Result<(), DbError> {
    let ignored = db.read(|conn| Ok(crate::settings::load(conn)?.ignored_checks))?;
    if ignored.is_empty() {
        return Ok(());
    }
    let mut red: Vec<&mut PrRow> = batch
        .prs
        .iter_mut()
        .filter(|p| matches!(p.ci_state.as_deref(), Some("FAILURE" | "ERROR")))
        .collect();
    for chunk in red.chunks_mut(checks::BATCH) {
        let ids: Vec<&str> = chunk.iter().map(|p| p.node_id.as_str()).collect();
        let Ok(states) = checks::states_without(c, &ids, &ignored).await else {
            break;
        };
        for (pr, state) in chunk.iter_mut().zip(states) {
            if let Some(s) = state {
                pr.ci_state = Some(s.to_string());
            }
        }
    }
    Ok(())
}

/// Syncs one org: runs its three searches (involves, review-requested,
/// author; each paginated) via `discover_org`, merges them with `to_batch`,
/// and writes the batch with `Db::upsert_discovery` in one transaction.
///
/// Returns the org's outcome, the same value `discover_enabled` puts in
/// `OrgOutcome::result`: `Ok(n)` with the number of distinct PRs stored, or
/// the error that stopped it. Nothing is written unless all three searches
/// and the merge succeed, and a failed write rolls back, so on any `Err` the
/// org's previously stored data is left as it was.
///
/// This is the single implementation of a per-org pass: `discover_enabled`
/// is a loop over it, and callers that sync one org at a time (for example
/// to report per-org progress) call it directly instead of copying its body.
/// The signature is stable.
pub async fn sync_org<C: GhClient>(
    c: &C,
    db: &Db,
    org: &EnabledOrg,
) -> Result<usize, OrgSyncError> {
    #[cfg(test)]
    trace::entered(org);
    let ignored = ignored_repos(db, org.id)?;
    let found = discover_ignoring(c, &org.login, &ignored).await?;
    let mut batch = to_batch(&found)?;
    leave_out_ignored_checks(c, db, &mut batch).await?;
    // CI and merge state change without the PR's `updatedAt`, so the detail
    // pass would not revisit it: recompute here, with the new values.
    db.upsert_discovery_then(org.id, &batch, crate::inbox::recompute_hook)?;
    Ok(batch.prs.len())
}

/// Runs discovery for every enabled org, in id order. Each org is fetched
/// in full before anything is written, and written in one transaction, so a
/// failure leaves that org's previous data and every other org's data as is.
/// Exactly a loop over [`sync_org`]; it adds no per-org logic of its own.
pub async fn discover_enabled<C: GhClient>(c: &C, db: &Db) -> Result<Vec<OrgOutcome>, DbError> {
    let mut out = Vec::new();
    for org in enabled_orgs(db)? {
        let result = sync_org(c, db, &org).await;
        out.push(OrgOutcome { org, result });
    }
    Ok(out)
}

/// Test-only probe: records each `sync_org` entry on this thread, so tests
/// can see which path a pass went through by behaviour, not source text.
#[cfg(test)]
pub(crate) mod trace {
    use super::EnabledOrg;
    use std::cell::RefCell;

    thread_local!(static ENTERED: RefCell<Vec<EnabledOrg>> = const { RefCell::new(Vec::new()) });

    pub(crate) fn entered(org: &EnabledOrg) {
        ENTERED.with(|e| e.borrow_mut().push(org.clone()));
    }

    /// The orgs `sync_org` was entered with since the last call; clears.
    pub(crate) fn take() -> Vec<EnabledOrg> {
        ENTERED.with(|e| std::mem::take(&mut *e.borrow_mut()))
    }
}

#[cfg(test)]
#[path = "ignored_checks_tests.rs"]
mod ignored_checks_tests;
