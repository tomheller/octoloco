//! Test support for the detail sync loop (#45): a temp DB seeded through
//! discovery, and a counting fake `GhClient` that answers batched detail
//! queries from a per-PR "remote" table and records every call it gets.

use crate::db::Db;
use crate::db::discovery::{DiscoveryBatch, PrRow, RepoRow};
use crate::gh::client::GhClient;
use crate::gh::detail::{alias, batch_query};
use crate::gh::error::GhError;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;

pub const NOW: &str = "2026-11-18T12:00:00Z";
pub const T1: &str = "2026-11-01T10:00:00Z";
pub const T2: &str = "2026-11-02T10:00:00Z";
pub const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
pub const SHA_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const REPO: &str = "R_kgDODetail";

pub fn pr_id(n: u64) -> String {
    format!("PR_kwDODetail{n:04}")
}

pub struct TempDb {
    pub db: Db,
    dir: PathBuf,
}

impl Drop for TempDb {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn temp_db(tag: &str) -> TempDb {
    let dir = std::env::temp_dir().join(format!("octoloco-detail-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("t.db")).unwrap();
    db.write(|c| {
        c.execute("INSERT INTO account (id, login) VALUES (1, 'me')", [])?;
        c.execute(
            "INSERT INTO org (id, account_id, login, enabled) VALUES (1, 1, 'acme', 1)",
            [],
        )?;
        Ok(())
    })
    .unwrap();
    TempDb { db, dir }
}

/// What discovery reports for one PR: number, `updatedAt`, head sha.
pub type Seen = (u64, &'static str, Option<&'static str>);

/// Stores PRs the way discovery does (`Db::upsert_discovery`).
pub fn discover(db: &Db, prs: &[Seen]) {
    let batch = DiscoveryBatch {
        repos: vec![RepoRow {
            node_id: REPO.into(),
            name: "widgets".into(),
            full_name: "acme/widgets".into(),
            default_branch: None,
            is_archived: false,
        }],
        prs: prs
            .iter()
            .map(|&(n, updated, head)| PrRow {
                node_id: pr_id(n),
                repo_node_id: REPO.into(),
                number: n as i64,
                title: format!("PR {n}"),
                body: None,
                url: format!("https://github.com/acme/widgets/pull/{n}"),
                author_login: Some("alice".into()),
                state: "OPEN".into(),
                is_draft: false,
                head_ref: None,
                head_sha: head.map(String::from),
                base_ref: None,
                review_decision: None,
                mergeable: None,
                merge_state_status: None,
                ci_state: None,
                additions: None,
                deletions: None,
                changed_files: None,
                created_at: "2026-10-01T00:00:00Z".into(),
                remote_updated_at: updated.into(),
                closed_at: None,
                merged_at: None,
                participants: vec![],
                labels: vec![],
            })
            .collect(),
    };
    db.upsert_discovery(1, &batch).unwrap();
}

/// A counting fake `gh`: answers each batched detail query from `remote`
/// (node id -> (`updatedAt`, head sha)), records the ids of every call,
/// fails any batch holding a `gh_fail` id, and returns a DB-invalid comment
/// URL for any `bad_row` id.
#[derive(Default)]
pub struct FakeGh {
    pub remote: Mutex<HashMap<String, (String, String)>>,
    pub gh_fail: HashSet<String>,
    pub bad_row: HashSet<String>,
    /// Per-PR `files` node: (totalCount, nodes); absent means no files.
    pub files: Mutex<HashMap<String, (u64, Vec<Value>)>>,
    calls: Mutex<Vec<Vec<String>>>,
}

impl FakeGh {
    pub fn with(prs: &[(u64, &str, &str)]) -> Self {
        let f = FakeGh::default();
        for &(n, u, h) in prs {
            f.set(n, u, h);
        }
        f
    }
    pub fn set(&self, n: u64, updated: &str, head: &str) {
        self.remote
            .lock()
            .unwrap()
            .insert(pr_id(n), (updated.into(), head.into()));
    }
    /// Sets PR `n`'s remote files: `total` files in all, of which `page`
    /// (path, additions, deletions, GitHub change type) are returned.
    pub fn set_files(&self, n: u64, total: u64, page: &[(&str, u64, u64, &str)]) {
        let nodes = page
            .iter()
            .map(|&(path, a, d, t)| {
                json!({"path": path, "additions": a, "deletions": d, "changeType": t})
            })
            .collect();
        self.files.lock().unwrap().insert(pr_id(n), (total, nodes));
    }
    /// Ids of every gh call so far, one Vec per call, in call order.
    pub fn calls(&self) -> Vec<Vec<String>> {
        self.calls.lock().unwrap().clone()
    }
    /// Every id fetched so far, flattened.
    pub fn fetched(&self) -> Vec<String> {
        self.calls().concat()
    }
    pub fn reset(&self) {
        self.calls.lock().unwrap().clear();
    }
    fn node(&self, id: &str) -> Value {
        let (updated, head) = self.remote.lock().unwrap().get(id).cloned().unwrap();
        let url = if self.bad_row.contains(id) {
            "http://insecure.example/c".to_string()
        } else {
            format!("https://github.com/acme/widgets/pull/1#c-{id}")
        };
        let (total, nodes) = self
            .files
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .unwrap_or_default();
        json!({
            "id": id,
            "number": id[id.len() - 4..].parse::<u64>().unwrap(),
            "updatedAt": updated,
            "headRefOid": head,
            "reviews": {"nodes": []},
            "reviewThreads": {"nodes": []},
            "files": {"totalCount": total, "nodes": nodes},
            "comments": {"nodes": [{
                "id": format!("IC_{id}"),
                "bodyText": format!("comment at {updated}"),
                "url": url,
                "createdAt": updated,
                "author": {"__typename": "User", "login": "bob"},
            }]},
            "commits": {"nodes": []},
            "timelineItems": {"nodes": []},
        })
    }
}

impl GhClient for FakeGh {
    async fn auth_status(&self) -> Result<String, GhError> {
        Err(GhError::Forbidden("unused".into()))
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        Err(GhError::Forbidden("unused".into()))
    }
    async fn graphql(&self, query: &str, vars: &[(&str, &str)]) -> Result<Value, GhError> {
        // Only the aliased by-node-id batch query is ever sent (S11).
        assert_eq!(query, batch_query(vars.len()).unwrap());
        let ids: Vec<String> = (0..vars.len())
            .map(|i| {
                let k = format!("id{i}");
                vars.iter().find(|(n, _)| *n == k).unwrap().1.to_string()
            })
            .collect();
        self.calls.lock().unwrap().push(ids.clone());
        if ids.iter().any(|i| self.gh_fail.contains(i)) {
            return Err(GhError::Network("fake batch failure".into()));
        }
        let data: serde_json::Map<String, Value> = ids
            .iter()
            .enumerate()
            .map(|(i, id)| (alias(i), self.node(id)))
            .collect();
        Ok(json!({ "data": data }))
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        Err(GhError::Forbidden("unused".into()))
    }
    async fn my_teams(&self, _page: u32) -> Result<Value, GhError> {
        Err(GhError::Forbidden("unused".into()))
    }
}

/// The stored detail version (`etag` = updatedAt, `cursor` = head sha).
pub fn version(db: &Db, n: u64) -> Option<(Option<String>, Option<String>)> {
    db.read(|c| {
        Ok(c.query_row(
            "SELECT etag, cursor FROM sync_state WHERE scope = ?1",
            [super::detail::detail_scope(&pr_id(n))],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok())
    })
    .unwrap()
}

/// Whether PR `n` has stored detail rows (its fake comment).
pub fn has_detail(db: &Db, n: u64) -> bool {
    db.read(|c| crate::db::detail::load_detail(c, &pr_id(n)))
        .unwrap()
        .is_some_and(|d| !d.comments.is_empty())
}

pub fn ids(ns: impl IntoIterator<Item = u64>) -> Vec<String> {
    ns.into_iter().map(pr_id).collect()
}

pub fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}
