//! U77: the branch map of a repo: my open PRs and the clone's own branches,
//! what each builds on, and how far it is from there. From stored data and
//! the clone; `refresh_repo_map` fetches first. Nothing is checked out,
//! merged or pushed.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use crate::db::{Db, DbError, DbResult};
use crate::git::GitError;
use crate::git::map as git;
use crate::git::open_worktree::APP_BRANCHES;
use crate::git::reconcile::all_worktrees;

/// Most PRs, and most branches without one, on a map.
const MOST_PRS: usize = 200;
const MOST_BRANCHES: usize = 60;
/// How many branches are measured at once.
const AT_ONCE: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum MapError {
    UnknownRepo,
    NotCloned,
    GitMissing,
    /// The branches could not be fetched.
    Fetch,
    Git,
    Database,
}

impl From<DbError> for MapError {
    fn from(_: DbError) -> Self {
        Self::Database
    }
}

impl From<GitError> for MapError {
    fn from(e: GitError) -> Self {
        match e {
            GitError::GitMissing => Self::GitMissing,
            _ => Self::Git,
        }
    }
}

/// The PR of a branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct MapPr {
    pub node_id: String,
    pub number: i32,
    pub title: String,
    pub url: String,
    pub author: Option<String>,
    pub mine: bool,
    pub draft: bool,
    /// Why it is in my inbox under "Needs me", if it is.
    pub needs_me: Option<String>,
    pub conflict: bool,
    pub ci_failing: bool,
    pub approved: bool,
}

/// A merged or closed PR a leftover branch belonged to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct OldPr {
    pub number: i32,
    pub merged: bool,
}

/// One branch on the map.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct MapBranch {
    /// Stable between reads.
    pub id: String,
    pub name: String,
    /// The open PR; without one it is a branch of the clone, or one a PR
    /// builds on.
    pub pr: Option<MapPr>,
    pub old_pr: Option<OldPr>,
    /// It is only known as what a PR builds on.
    pub base_only: bool,
    /// The branch it builds on, by `id`; none is the default branch.
    pub parent: Option<String>,
    /// Commits it adds to what it builds on, and lacks from it.
    pub ahead: Option<u32>,
    pub behind: Option<u32>,
    /// How many changes back it left the default branch; only when it builds
    /// on that.
    pub steps_back: Option<u32>,
    /// The folder it is checked out in.
    pub folder: Option<String>,
    /// That folder is the clone itself.
    pub in_clone: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct RepoMap {
    pub default_branch: String,
    pub cloned: bool,
    /// When the map last fetched.
    pub fetched_at: Option<String>,
    pub branches: Vec<MapBranch>,
    /// Branches of the clone left out: all their commits are in the default
    /// branch already.
    pub in_main: u32,
    /// PRs and branches left out because there are too many.
    pub more: u32,
}

struct Repo {
    main: String,
    clone: Option<PathBuf>,
    fetched_at: Option<String>,
}

struct Pr {
    head: Option<String>,
    base: Option<String>,
    sha: Option<String>,
    /// Its head branch is in a fork, so nothing here builds on it.
    fork: bool,
    pr: MapPr,
}

fn repo(c: &rusqlite::Connection, id: i32) -> DbResult<Option<Repo>> {
    Ok(c.query_row(
        "SELECT default_branch, local_path, map_fetched_at FROM repo WHERE id = ?1",
        [id],
        |r| {
            let (main, clone): (Option<String>, Option<String>) = (r.get(0)?, r.get(1)?);
            Ok(Repo {
                main: main.unwrap_or_else(|| "main".into()),
                clone: clone.filter(|p| !p.is_empty()).map(PathBuf::from),
                fetched_at: r.get(2)?,
            })
        },
    )
    .optional()?)
}

fn open_prs(c: &rusqlite::Connection, repo_id: i32) -> DbResult<Vec<Pr>> {
    Ok(c.prepare(
        "SELECT p.node_id, p.number, p.title, p.url, p.author_login, p.is_draft,
                p.head_ref, p.base_ref, p.head_sha, p.mergeable, p.ci_state, p.review_decision,
                coalesce(lower(p.author_login) =
                    (SELECT lower(login) FROM v_pr_me WHERE pr_id = p.node_id), 0),
                (SELECT v.reason FROM v_inbox v
                  WHERE v.node_id = p.node_id AND v.bucket = 'NEEDS_ME'),
                -- A branch into one of its own name is a fork's for sure.
                p.is_fork = 1 OR p.head_ref IS p.base_ref
           FROM pull_request p
          WHERE p.repo_id = ?1 AND p.state = 'OPEN'
          ORDER BY p.remote_updated_at DESC, p.number DESC",
    )?
    .query_map([repo_id], |r| {
        let is = |i: usize, what: &[&str]| -> rusqlite::Result<bool> {
            let v: Option<String> = r.get(i)?;
            Ok(v.is_some_and(|v| what.contains(&v.as_str())))
        };
        Ok(Pr {
            head: r.get(6)?,
            base: r.get(7)?,
            sha: r.get(8)?,
            fork: r.get(14)?,
            pr: MapPr {
                node_id: r.get(0)?,
                number: r.get(1)?,
                title: r.get(2)?,
                url: r.get(3)?,
                author: r.get(4)?,
                draft: r.get(5)?,
                conflict: is(9, &["CONFLICTING"])?,
                ci_failing: is(10, &["FAILURE", "ERROR"])?,
                approved: is(11, &["APPROVED"])?,
                mine: r.get(12)?,
                needs_me: r.get(13)?,
            },
        })
    })?
    .collect::<Result<_, _>>()?)
}

/// The merged or closed PR per local branch it may have left behind: mine by
/// their head branch, anybody's by the name the app gives its worktrees.
fn old_prs(c: &rusqlite::Connection, repo_id: i32) -> DbResult<HashMap<String, OldPr>> {
    let mut mine: HashMap<String, OldPr> = c
        .prepare(
            "SELECT p.head_ref, p.number, p.state = 'MERGED' FROM pull_request p
          WHERE p.repo_id = ?1 AND p.state <> 'OPEN' AND p.head_ref IS NOT NULL
            -- Someone else's branch may be called like one of mine.
            AND lower(p.author_login) = (SELECT lower(login) FROM v_pr_me WHERE pr_id = p.node_id)
          ORDER BY p.number",
        )?
        .query_map([repo_id], |r| {
            Ok((
                r.get(0)?,
                OldPr {
                    number: r.get(1)?,
                    merged: r.get(2)?,
                },
            ))
        })?
        .collect::<Result<_, _>>()?;
    let all: Vec<OldPr> = c
        .prepare(
            "SELECT number, state = 'MERGED' FROM pull_request
              WHERE repo_id = ?1 AND state <> 'OPEN'",
        )?
        .query_map([repo_id], |r| {
            Ok(OldPr {
                number: r.get(0)?,
                merged: r.get(1)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    mine.extend(
        all.into_iter()
            .map(|p| (format!("{APP_BRANCHES}{}", p.number), p)),
    );
    Ok(mine)
}

fn pr_id(n: i32) -> String {
    format!("pr:{n}")
}

/// The open PRs as branches, each on the PR or branch it builds on, and the
/// commit each is at when the clone has it.
fn from_prs(prs: Vec<Pr>, main: &str, clone: Option<&Path>) -> Vec<(MapBranch, Option<String>)> {
    let mut by_head: HashMap<String, i32> = HashMap::new();
    for p in prs.iter().filter(|p| !p.fork) {
        if let Some(h) = p.head.as_ref().filter(|h| *h != main) {
            let n = by_head.entry(h.clone()).or_insert(p.pr.number);
            *n = p.pr.number.min(*n);
        }
    }
    let on: HashMap<i32, i32> = prs
        .iter()
        .filter_map(|p| Some((p.pr.number, *by_head.get(p.base.as_ref()?)?)))
        .collect();
    // Branches that go in a circle build on nothing.
    let circular = |n: i32| {
        let mut seen = HashSet::from([n]);
        let mut at = n;
        while let Some(&below) = on.get(&at) {
            if !seen.insert(below) {
                return true;
            }
            at = below;
        }
        false
    };
    let mut bases: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for p in prs {
        let base = p.base.filter(|b| b != main);
        let below = on.get(&p.pr.number).filter(|_| !circular(p.pr.number));
        let parent = match (below, base) {
            (Some(n), _) => Some(pr_id(*n)),
            (None, Some(b)) if !by_head.contains_key(&b) => {
                if !bases.contains(&b) {
                    bases.push(b.clone());
                }
                Some(format!("base:{b}"))
            }
            _ => None,
        };
        let tip = clone.and_then(|c| git::pr_tip(c, p.pr.number, p.sha.as_deref()));
        out.push((
            branch(
                pr_id(p.pr.number),
                p.head.unwrap_or_default(),
                parent,
                Some(p.pr),
            ),
            tip,
        ));
    }
    for b in bases {
        let tip = clone.and_then(|c| git::remote_tip(c, &b));
        let mut m = branch(format!("base:{b}"), b, None, None);
        m.base_only = true;
        out.push((m, tip));
    }
    out
}

fn branch(id: String, name: String, parent: Option<String>, pr: Option<MapPr>) -> MapBranch {
    MapBranch {
        id,
        name,
        pr,
        old_pr: None,
        base_only: false,
        parent,
        ahead: None,
        behind: None,
        steps_back: None,
        folder: None,
        in_clone: false,
    }
}

/// Fills in how far each branch is from what it builds on.
fn measure(clone: &Path, main: &str, all: &mut [(MapBranch, Option<String>)]) {
    let tips: HashMap<String, String> = all
        .iter()
        .filter_map(|(b, tip)| Some((b.id.clone(), tip.clone()?)))
        .collect();
    let tips = &tips;
    let part = all.len().div_ceil(AT_ONCE).max(1);
    std::thread::scope(|s| {
        for some in all.chunks_mut(part) {
            s.spawn(move || {
                for (b, tip) in some {
                    let Some(tip) = tip else { continue };
                    let from = match &b.parent {
                        Some(p) => tips.get(p).map(String::as_str),
                        None => Some(main),
                    };
                    let Some(d) = from.and_then(|f| git::distance(clone, f, tip)) else {
                        continue;
                    };
                    b.ahead = Some(d.ahead);
                    b.behind = Some(d.behind);
                    if b.parent.is_none() {
                        b.steps_back = git::steps_back(clone, main, tip);
                    }
                }
            });
        }
    });
}

/// The map from what is stored and in the clone, without the network.
pub fn repo_map_with(db: &Db, repo_id: i32) -> Result<RepoMap, MapError> {
    let (repo, mut prs, old) = db.read(|c| {
        Ok((
            repo(c, repo_id)?,
            open_prs(c, repo_id)?,
            old_prs(c, repo_id)?,
        ))
    })?;
    let repo = repo.ok_or(MapError::UnknownRepo)?;
    let mut more = prs.len().saturating_sub(MOST_PRS);
    prs.truncate(MOST_PRS);
    // A clone whose folder is gone is no clone.
    let clone = repo.clone.filter(|p| p.is_dir());
    let mut all = from_prs(prs, &repo.main, clone.as_deref());
    let mut in_main = 0;
    if let Some(clone) = &clone {
        let trees = all_worktrees(clone)?;
        let mut folders: HashMap<&str, (String, bool)> = HashMap::new();
        for (i, t) in trees.iter().enumerate() {
            if let Some(b) = &t.branch {
                folders.insert(b, (t.path.to_string_lossy().into_owned(), i == 0));
            }
        }
        let main = git::main_tip(clone, &repo.main);
        let merged = match &main {
            Some(tip) => git::merged_branches(clone, tip)?,
            None => HashSet::new(),
        };
        let mut left = Vec::new();
        for b in git::local_branches(clone)? {
            // The default branch is the line itself.
            if b.name == repo.main {
                continue;
            }
            let of_app = b
                .name
                .strip_prefix(APP_BRANCHES)
                .and_then(|n| n.parse::<i32>().ok());
            let at = folders.get(b.name.as_str()).cloned();
            let known = all.iter_mut().find(|(m, _)| match (&m.pr, of_app) {
                (Some(p), Some(n)) => p.number == n,
                (Some(p), None) => p.mine && m.name == b.name,
                (None, _) => m.name == b.name,
            });
            if let Some((m, tip)) = known {
                if let Some((folder, here)) = at {
                    m.folder = Some(folder);
                    m.in_clone = here;
                }
                tip.get_or_insert(b.sha);
                continue;
            }
            // One checked out somewhere is shown whatever its place.
            if at.is_none() && merged.contains(&b.name) {
                in_main += 1;
                continue;
            }
            let mut m = branch(format!("local:{}", b.name), b.name, None, None);
            m.old_pr = old.get(&m.name).cloned();
            if let Some((folder, here)) = at {
                m.folder = Some(folder);
                m.in_clone = here;
            }
            left.push((m, Some(b.sha)));
        }
        if let Some(main) = &main {
            left.sort_by_key(|(b, _)| b.folder.is_none());
            more += left.len().saturating_sub(MOST_BRANCHES);
            left.truncate(MOST_BRANCHES);
            all.extend(left);
            measure(clone, main, &mut all);
        } else {
            all.extend(left);
        }
    }
    Ok(RepoMap {
        default_branch: repo.main,
        cloned: clone.is_some(),
        fetched_at: repo.fetched_at,
        branches: all.into_iter().map(|(b, _)| b).collect(),
        in_main,
        more: u32::try_from(more).unwrap_or(u32::MAX),
    })
}

/// Fetches the default branch and the PRs' heads into the clone, then reads
/// the map.
pub fn refresh_repo_map_with(db: &Db, repo_id: i32, now: &str) -> Result<RepoMap, MapError> {
    let (repo, prs) = db.read(|c| Ok((repo(c, repo_id)?, open_prs(c, repo_id)?)))?;
    let repo = repo.ok_or(MapError::UnknownRepo)?;
    let clone = repo
        .clone
        .filter(|p| p.is_dir())
        .ok_or(MapError::NotCloned)?;
    let numbers: Vec<i32> = prs.iter().take(MOST_PRS).map(|p| p.pr.number).collect();
    git::fetch(&clone, &repo.main, &numbers).map_err(|e| match e {
        GitError::GitMissing => MapError::GitMissing,
        _ => MapError::Fetch,
    })?;
    db.write(|c| {
        c.execute(
            "UPDATE repo SET map_fetched_at = ?2 WHERE id = ?1",
            params![repo_id, now],
        )?;
        Ok(())
    })?;
    repo_map_with(db, repo_id)
}

async fn blocking<F>(f: F) -> Result<RepoMap, MapError>
where
    F: FnOnce() -> Result<RepoMap, MapError> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|_| MapError::Git)?
}

/// A repo's branch map as this machine knows it.
#[tauri::command]
#[specta::specta]
pub async fn repo_map(db: State<'_, Arc<Db>>, repo_id: i32) -> Result<RepoMap, MapError> {
    let db = Arc::clone(&db);
    blocking(move || repo_map_with(&db, repo_id)).await
}

/// Fetches from GitHub, then reads the branch map.
#[tauri::command]
#[specta::specta]
pub async fn refresh_repo_map(db: State<'_, Arc<Db>>, repo_id: i32) -> Result<RepoMap, MapError> {
    let db = Arc::clone(&db);
    blocking(move || refresh_repo_map_with(&db, repo_id, &crate::db::writers::now_iso())).await
}

#[cfg(test)]
#[path = "repo_map_tests.rs"]
mod repo_map_tests;
