//! #7 (S4): the closure sweep. OPEN PRs absent from their org's latest
//! discovery are fetched by node id (batched, at most MAX_BATCH per query)
//! and marked MERGED / CLOSED in the DB, one transaction per batch.
//! Behaviour is proven with a counting fake `GhClient` and, for "no gh
//! call", with a logging fake `gh` first on PATH behind the real client.

use super::detail_test_support::{Seen, T1, T2, TempDb, discover, pr_id, temp_db};
use super::sweep::*;
use crate::db::{Db, DbError, DbResult};
use crate::gh::client::{self, GhClient};
use crate::gh::detail::{MAX_BATCH, alias, batch_query};
use crate::gh::error::GhError;
use rusqlite::Transaction;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const NOW: &str = "2026-11-18T12:00:00Z";
/// Summary stamp of an older discovery run.
const OLD: &str = "2026-11-18T09:00:00Z";
/// `last_started` of the org's latest discovery run.
const RUN: &str = "2026-11-18T10:00:00Z";
/// Summary stamp written by that run (the PRs it found).
const RUN_WRITE: &str = "2026-11-18T10:00:05Z";
/// A later discovery run.
const RUN2: &str = "2026-11-18T11:00:00Z";
const MERGED_AT: &str = "2026-11-18T09:30:00Z";
const CLOSED_AT: &str = "2026-11-18T09:40:00Z";
const REOPENED_AT: &str = "2026-11-18T09:50:00Z";
const SHA: &str = "cccccccccccccccccccccccccccccccccccccccc";

fn no_recompute(_: &Transaction, _: &[String]) -> DbResult<()> {
    Ok(())
}

fn num(id: &str) -> u64 {
    id[id.len() - 4..].parse().unwrap()
}

fn nums(ids: &[String]) -> Vec<u64> {
    let mut v: Vec<u64> = ids.iter().map(|i| num(i)).collect();
    v.sort();
    v
}

// ---- seeding ----------------------------------------------------------

/// Stores PRs 1..=n as OPEN through discovery, all stamped by an older run.
fn seed(tag: &str, n: u64) -> TempDb {
    let t = temp_db(&format!("sweep-{tag}"));
    let seen: Vec<Seen> = (1..=n).map(|i| (i, T1, None)).collect();
    discover(&t.db, &seen);
    t.db.write(|c| {
        c.execute("UPDATE pull_request SET summary_fetched_at = ?1", [OLD])?;
        Ok(())
    })
    .unwrap();
    t
}

/// Records a discovery run of org `acme` started at `started`, `error`
/// being its failure code.
fn discovery_run(db: &Db, started: &str, error: Option<&str>) {
    db.record_sync_run(&discovery_scope("acme"), started, NOW, error)
        .unwrap();
}

/// Marks PRs as found by the discovery run started at `RUN`.
fn present(db: &Db, ns: &[u64]) {
    stamp(db, ns, RUN_WRITE);
}

fn stamp(db: &Db, ns: &[u64], at: &str) {
    db.write(|c| {
        for &n in ns {
            c.execute(
                "UPDATE pull_request SET summary_fetched_at = ?2 WHERE node_id = ?1",
                rusqlite::params![pr_id(n), at],
            )?;
        }
        Ok(())
    })
    .unwrap();
}

fn set_state(db: &Db, n: u64, state: &str) {
    db.write(|c| {
        c.execute(
            "UPDATE pull_request SET state = ?2 WHERE node_id = ?1",
            rusqlite::params![pr_id(n), state],
        )?;
        Ok(())
    })
    .unwrap();
}

/// (state, merged_at, closed_at) of PR `n`.
fn state(db: &Db, n: u64) -> (String, Option<String>, Option<String>) {
    db.read(|c| {
        Ok(c.query_row(
            "SELECT state, merged_at, closed_at FROM pull_request WHERE node_id = ?1",
            [pr_id(n)],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?)
    })
    .unwrap()
}

fn st(db: &Db, n: u64) -> String {
    state(db, n).0
}

// ---- counting fake GhClient --------------------------------------------

/// What GitHub says happened to one PR, in timeline order.
#[derive(Clone, Copy)]
enum Ev {
    Merged(&'static str),
    Closed(&'static str),
    Reopened(&'static str),
}

/// Answers batched detail queries from `remote` (absent -> no events, i.e.
/// still open), records the ids of every call, fails any batch holding a
/// `gh_fail` id.
#[derive(Default)]
struct CountingGh {
    remote: HashMap<String, Vec<Ev>>,
    gh_fail: Mutex<HashSet<String>>,
    calls: Mutex<Vec<Vec<String>>>,
}

impl CountingGh {
    fn with(prs: &[(u64, &[Ev])]) -> Self {
        CountingGh {
            remote: prs.iter().map(|(n, e)| (pr_id(*n), e.to_vec())).collect(),
            ..Default::default()
        }
    }
    fn calls(&self) -> Vec<Vec<String>> {
        self.calls.lock().unwrap().clone()
    }
    fn fetched(&self) -> Vec<u64> {
        nums(&self.calls().concat())
    }
    fn reset(&self) {
        self.calls.lock().unwrap().clear();
    }
    fn fail(&self, id: String) {
        self.gh_fail.lock().unwrap().insert(id);
    }
    fn heal(&self) {
        self.gh_fail.lock().unwrap().clear();
    }
}

fn event_json(id: &str, i: usize, e: Ev) -> Value {
    let actor = json!({"__typename": "User", "login": "bob"});
    let eid = |p: &str| format!("{p}_{}x{i}", &id[3..]);
    match e {
        Ev::Merged(at) => json!({"__typename": "MergedEvent", "id": eid("ME"),
            "createdAt": at, "actor": actor, "commit": {"oid": SHA}}),
        Ev::Closed(at) => json!({"__typename": "ClosedEvent", "id": eid("CE"),
            "createdAt": at, "actor": actor}),
        Ev::Reopened(at) => json!({"__typename": "ReopenedEvent", "id": eid("RE"),
            "createdAt": at, "actor": actor}),
    }
}

/// One PR node as the detail query returns it.
fn node(id: &str, events: &[Ev]) -> Value {
    json!({
        "id": id,
        "number": num(id),
        "updatedAt": T2,
        "headRefOid": SHA,
        "reviews": {"nodes": []},
        "reviewThreads": {"nodes": []},
        "comments": {"nodes": []},
        "commits": {"nodes": []},
        "timelineItems": {"nodes": events.iter().enumerate()
            .map(|(i, e)| event_json(id, i, *e)).collect::<Vec<_>>()},
    })
}

impl GhClient for CountingGh {
    async fn auth_status(&self) -> Result<String, GhError> {
        unreachable!("the sweep only uses graphql")
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        unreachable!("the sweep only uses graphql")
    }
    async fn graphql(&self, query: &str, vars: &[(&str, &str)]) -> Result<Value, GhError> {
        // Only the aliased by-node-id batch query is ever sent.
        assert_eq!(query, batch_query(vars.len()).unwrap());
        let ids: Vec<String> = (0..vars.len())
            .map(|i| {
                let k = format!("id{i}");
                vars.iter().find(|(n, _)| *n == k).unwrap().1.to_string()
            })
            .collect();
        self.calls.lock().unwrap().push(ids.clone());
        if ids.iter().any(|i| self.gh_fail.lock().unwrap().contains(i)) {
            return Err(GhError::Network("fake batch failure".into()));
        }
        let data: serde_json::Map<String, Value> = ids
            .iter()
            .enumerate()
            .map(|(i, id)| {
                let ev = self.remote.get(id).cloned().unwrap_or_default();
                (alias(i), node(id, &ev))
            })
            .collect();
        Ok(json!({ "data": data }))
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        unreachable!("the sweep only uses graphql")
    }
    async fn my_teams(&self, _page: u32) -> Result<Value, GhError> {
        unreachable!("the sweep only uses graphql")
    }
}

async fn sweep(gh: &CountingGh, db: &Db) -> SweepRun {
    sweep_closures(gh, db, NOW, no_recompute).await.unwrap()
}

// --- S4 clause 1 (#7): PRs missing from discovery are fetched by id and marked merged/closed in the DB ---

#[tokio::test]
async fn s4_clause1_absent_open_prs_fetched_by_id_and_marked_merged_closed() {
    let t = seed("marks", 5);
    discovery_run(&t.db, RUN, None);
    present(&t.db, &[1, 2]);
    let gh = CountingGh::with(&[
        (3, &[Ev::Merged(MERGED_AT)]),
        (4, &[Ev::Closed(CLOSED_AT)]),
        (5, &[Ev::Closed(CLOSED_AT), Ev::Reopened(REOPENED_AT)]),
    ]);
    let r = sweep(&gh, &t.db).await;

    assert_eq!(gh.calls().len(), 1, "one batched query");
    assert_eq!(
        gh.fetched(),
        vec![3, 4, 5],
        "only the absent PRs, by node id"
    );
    assert_eq!(
        r.swept(),
        Swept {
            merged: 1,
            closed: 1,
            still_open: 1
        }
    );
    assert_eq!(
        state(&t.db, 3),
        (
            "MERGED".into(),
            Some(MERGED_AT.into()),
            Some(MERGED_AT.into())
        )
    );
    assert_eq!(
        state(&t.db, 4),
        ("CLOSED".into(), None, Some(CLOSED_AT.into()))
    );
    assert_eq!(st(&t.db, 5), "OPEN", "reopened PR stays open");
    assert_eq!(st(&t.db, 1), "OPEN");
    assert_eq!(st(&t.db, 2), "OPEN");
}

#[tokio::test]
async fn s4_clause1_only_open_prs_are_selected() {
    let t = seed("open-only", 4);
    discovery_run(&t.db, RUN, None);
    // All four are absent; 2 and 3 are already closed/merged in the DB.
    set_state(&t.db, 2, "CLOSED");
    set_state(&t.db, 3, "MERGED");
    let gh = CountingGh::with(&[(1, &[Ev::Merged(MERGED_AT)]), (4, &[Ev::Closed(CLOSED_AT)])]);
    sweep(&gh, &t.db).await;
    assert_eq!(
        gh.fetched(),
        vec![1, 4],
        "closed/merged PRs are never fetched"
    );
    assert_eq!(st(&t.db, 1), "MERGED");
    assert_eq!(st(&t.db, 4), "CLOSED");
}

#[tokio::test]
async fn s4_clause1_prs_present_in_latest_discovery_are_not_selected() {
    let t = seed("present", 6);
    discovery_run(&t.db, RUN, None);
    present(&t.db, &[1, 2, 3, 4, 5]);
    let gh = CountingGh::with(&[(6, &[Ev::Closed(CLOSED_AT)])]);
    let sel = t.db.read(absent_open_prs).unwrap();
    assert_eq!(
        sel,
        vec![Absent {
            node_id: pr_id(6),
            discovery_started: RUN.into()
        }]
    );
    sweep(&gh, &t.db).await;
    assert_eq!(gh.fetched(), vec![6]);
    for n in 1..=5 {
        assert_eq!(st(&t.db, n), "OPEN", "PR {n} found by discovery");
    }
}

#[tokio::test]
async fn s4_clause1_no_successful_discovery_or_disabled_org_means_no_sweep() {
    let t = seed("no-run", 3);
    let gh = CountingGh::default();
    // Never discovered: absence means nothing.
    sweep(&gh, &t.db).await;
    // Latest discovery failed.
    discovery_run(&t.db, RUN, Some("Network"));
    sweep(&gh, &t.db).await;
    assert!(gh.calls().is_empty(), "{:?}", gh.calls());
    // Succeeds, but the org is disabled.
    discovery_run(&t.db, RUN2, None);
    t.db.write(|c| {
        c.execute("UPDATE org SET enabled = 0", [])?;
        Ok(())
    })
    .unwrap();
    sweep(&gh, &t.db).await;
    assert!(gh.calls().is_empty(), "{:?}", gh.calls());
    // Re-enabled: now swept.
    t.db.write(|c| {
        c.execute("UPDATE org SET enabled = 1", [])?;
        Ok(())
    })
    .unwrap();
    sweep(&gh, &t.db).await;
    assert_eq!(gh.fetched(), vec![1, 2, 3]);
}

#[tokio::test]
async fn s4_clause1_batches_hold_at_most_max_batch_ids() {
    let t = seed("batches", 23);
    discovery_run(&t.db, RUN, None);
    let all: Vec<(u64, &[Ev])> = (1..=23)
        .map(|n| (n, &[Ev::Merged(MERGED_AT)][..]))
        .collect();
    let gh = CountingGh::with(&all);
    let r = sweep(&gh, &t.db).await;
    let sizes: Vec<usize> = gh.calls().iter().map(Vec::len).collect();
    assert_eq!(sizes, vec![MAX_BATCH, MAX_BATCH, 3]);
    assert!(r.batches.iter().all(|b| b.ids.len() <= MAX_BATCH));
    assert_eq!(gh.fetched(), (1..=23).collect::<Vec<_>>(), "each id once");
    assert_eq!(r.swept().merged, 23);
    for n in 1..=23 {
        assert_eq!(st(&t.db, n), "MERGED");
    }
}

#[tokio::test]
async fn s4_clause1_invalid_node_ids_are_skipped_and_reported_not_sent() {
    let t = seed("bad-id", 2);
    discovery_run(&t.db, RUN, None);
    let bad = "PR bad;id--x";
    t.db.write(|c| {
        c.execute(
            "INSERT INTO pull_request (node_id, repo_id, number, title, url, state,
                 created_at, remote_updated_at, summary_fetched_at)
             SELECT ?1, repo_id, 999, 't', 'https://github.com/acme/widgets/pull/999',
                 'OPEN', created_at, remote_updated_at, ?2 FROM pull_request LIMIT 1",
            rusqlite::params![bad, OLD],
        )?;
        Ok(())
    })
    .unwrap();
    let gh = CountingGh::with(&[(1, &[Ev::Closed(CLOSED_AT)]), (2, &[Ev::Closed(CLOSED_AT)])]);
    let r = sweep(&gh, &t.db).await;
    assert_eq!(r.skipped, vec![bad.to_string()]);
    assert!(
        gh.calls().concat().iter().all(|i| i != bad),
        "skipped id sent: {:?}",
        gh.calls()
    );
    assert_eq!(gh.fetched(), vec![1, 2]);
    assert_eq!(st(&t.db, 1), "CLOSED");
}

#[tokio::test]
async fn s4_clause1_failing_batch_keeps_others_and_is_retried_next_sweep() {
    let t = seed("fail", 25);
    discovery_run(&t.db, RUN, None);
    let all: Vec<(u64, &[Ev])> = (1..=25)
        .map(|n| (n, &[Ev::Closed(CLOSED_AT)][..]))
        .collect();
    let gh = CountingGh::with(&all);
    let order: Vec<String> =
        t.db.read(absent_open_prs)
            .unwrap()
            .into_iter()
            .map(|a| a.node_id)
            .collect();
    gh.fail(order[MAX_BATCH + 2].clone());
    let r = sweep(&gh, &t.db).await;
    assert_eq!(r.batches.len(), 3, "every batch is still sent");
    assert!(r.batches[0].result.is_ok());
    assert!(r.batches[1].result.is_err());
    assert!(r.batches[2].result.is_ok());
    let failed = r.batches[1].ids.clone();
    for id in &order {
        let want = if failed.contains(id) {
            "OPEN"
        } else {
            "CLOSED"
        };
        assert_eq!(st(&t.db, num(id)), want, "{id}");
    }
    // Next sweep: exactly the failed batch is selected again.
    gh.heal();
    gh.reset();
    let r2 = sweep(&gh, &t.db).await;
    assert_eq!(gh.fetched(), nums(&failed));
    assert!(r2.batches.iter().all(|b| b.result.is_ok()));
    for id in &order {
        assert_eq!(st(&t.db, num(id)), "CLOSED", "{id}");
    }
}

#[tokio::test]
async fn s4_clause1_local_state_is_never_touched() {
    let t = seed("local", 2);
    discovery_run(&t.db, RUN, None);
    let read = |db: &Db| -> Vec<(String, String, i64, Option<String>)> {
        db.read(|c| {
            let mut s = c.prepare(
                "SELECT pr_id, disposition, pinned, note FROM pr_local_state ORDER BY pr_id",
            )?;
            let rows = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
            Ok(rows.collect::<Result<Vec<_>, _>>()?)
        })
        .unwrap()
    };
    t.db.write(|c| {
        c.execute(
            "INSERT INTO pr_local_state (pr_id, disposition, pinned, note, handled_until)
             VALUES (?1, 'SNOOZED', 1, 'mine', '2026-11-01T00:00:00Z'),
                    (?2, 'DONE', 0, NULL, NULL)",
            [pr_id(1), pr_id(2)],
        )?;
        Ok(())
    })
    .unwrap();
    let before = read(&t.db);
    let gh = CountingGh::with(&[(1, &[Ev::Merged(MERGED_AT)]), (2, &[Ev::Closed(CLOSED_AT)])]);
    sweep(&gh, &t.db).await;
    assert_eq!(st(&t.db, 1), "MERGED");
    assert_eq!(read(&t.db), before, "pr_local_state unchanged");
}

#[tokio::test]
async fn s4_clause1_unchanged_world_makes_no_gh_call() {
    let t = seed("unchanged", 3);
    discovery_run(&t.db, RUN, None);
    present(&t.db, &[1]);
    // 2 merged; 3 still open on GitHub (the user lost involvement).
    let gh = CountingGh::with(&[(2, &[Ev::Merged(MERGED_AT)])]);
    sweep(&gh, &t.db).await;
    assert_eq!(gh.fetched(), vec![2, 3]);
    gh.reset();
    // Nothing changed: no call, not even for the still-open PR.
    let r = sweep(&gh, &t.db).await;
    assert!(gh.calls().is_empty(), "{:?}", gh.calls());
    assert!(r.batches.is_empty() && r.skipped.is_empty());
    // A newer discovery that again misses PR 3: it is checked once more.
    discovery_run(&t.db, RUN2, None);
    stamp(&t.db, &[1], "2026-11-18T11:00:03Z");
    sweep(&gh, &t.db).await;
    assert_eq!(gh.fetched(), vec![3]);
}

#[tokio::test]
async fn s4_clause1_state_write_is_one_transaction_per_batch() {
    let t = seed("tx", 12);
    discovery_run(&t.db, RUN, None);
    let all: Vec<(u64, &[Ev])> = (1..=12)
        .map(|n| (n, &[Ev::Merged(MERGED_AT)][..]))
        .collect();
    let gh = CountingGh::with(&all);
    let order: Vec<String> =
        t.db.read(absent_open_prs)
            .unwrap()
            .into_iter()
            .map(|a| a.node_id)
            .collect();
    let second: Vec<String> = order[MAX_BATCH..].to_vec();
    let seen: Mutex<Vec<(Vec<String>, Vec<String>)>> = Mutex::new(Vec::new());
    // The recompute hook runs inside the batch's transaction: it sees the
    // batch's new state, and failing it rolls the whole batch back.
    let recompute = |tx: &Transaction, ids: &[String]| -> DbResult<()> {
        let mut states = Vec::new();
        for id in ids {
            states.push(tx.query_row(
                "SELECT state FROM pull_request WHERE node_id = ?1",
                [id],
                |r| r.get::<_, String>(0),
            )?);
        }
        seen.lock().unwrap().push((ids.to_vec(), states));
        if ids == second.as_slice() {
            return Err(DbError::InvalidSyncErrorCode("boom".into()));
        }
        Ok(())
    };
    let r = sweep_closures(&gh, &t.db, NOW, recompute).await.unwrap();
    let seen = seen.into_inner().unwrap();
    assert_eq!(seen.len(), 2, "one hook call per batch");
    assert!(seen.iter().all(|(_, s)| s.iter().all(|x| x == "MERGED")));
    assert!(r.batches[0].result.is_ok());
    assert!(r.batches[1].result.is_err());
    for id in &order[..MAX_BATCH] {
        assert_eq!(st(&t.db, num(id)), "MERGED");
    }
    for id in &second {
        assert_eq!(st(&t.db, num(id)), "OPEN", "rolled back: {id}");
        let marker = t.db.sync_state(&sweep_scope(id)).unwrap();
        assert!(marker.is_none(), "no sweep marker after rollback");
    }
}

#[test]
fn s4_clause1_discovery_scope_matches_the_scope_sync_records() {
    assert_eq!(
        discovery_scope("acme"),
        crate::commands::sync::org_scope("acme")
    );
}

#[test]
fn s4_clause1_closure_is_read_from_the_timeline() {
    use crate::gh::detail::parse_batch;
    let id = pr_id(1);
    let p = |ev: &[Ev]| {
        let v = json!({"data": {"p0": node(&id, ev)}});
        parse_batch(&[id.as_str()], &v).unwrap().remove(0)
    };
    assert_eq!(closure_of(&p(&[])), Closure::Open);
    assert_eq!(
        closure_of(&p(&[Ev::Closed(CLOSED_AT)])),
        Closure::Closed {
            at: CLOSED_AT.into()
        }
    );
    assert_eq!(
        closure_of(&p(&[Ev::Closed(CLOSED_AT), Ev::Reopened(REOPENED_AT)])),
        Closure::Open
    );
    assert_eq!(
        closure_of(&p(&[Ev::Merged(MERGED_AT), Ev::Closed(CLOSED_AT)])),
        Closure::Merged {
            at: MERGED_AT.into()
        }
    );
}

// ---- fake `gh` on PATH behind the real client ---------------------------

/// A fake `gh` first on an injected PATH: appends each argv (one arg per
/// line, then `--END--`) to `calls.log` and prints `out.json`. The child
/// gets a fake token and a dead proxy, so nothing could reach GitHub.
struct PathGh {
    dir: PathBuf,
}

impl PathGh {
    fn new(tag: &str, stdout: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("octoloco-sweep-gh-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("out.json"), stdout).unwrap();
        let script = format!(
            "#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\" >> '{d}/calls.log'; done\n\
             printf '%s\\n' --END-- >> '{d}/calls.log'\ncat '{d}/out.json'\n",
            d = dir.display()
        );
        let gh = dir.join("gh");
        std::fs::write(&gh, script).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        PathGh { dir }
    }
    fn env(&self) -> HashMap<OsString, OsString> {
        [
            ("PATH", format!("{}:/usr/bin:/bin", self.dir.display())),
            ("GH_TOKEN", "fake-token-not-real".into()),
            ("HTTPS_PROXY", "http://127.0.0.1:9".into()),
            ("HTTP_PROXY", "http://127.0.0.1:9".into()),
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
        let mut out = vec![Vec::new()];
        for l in std::fs::read_to_string(log).unwrap().lines() {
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

impl Drop for PathGh {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The real graphql path (allow-list, host pin, env policy, spawn) with
/// only the parent environment injected, so `gh` resolves to the fake.
struct PathClient {
    env: HashMap<OsString, OsString>,
}

impl GhClient for PathClient {
    async fn auth_status(&self) -> Result<String, GhError> {
        unreachable!("the sweep only uses graphql")
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        unreachable!("the sweep only uses graphql")
    }
    async fn graphql(&self, q: &str, vars: &[(&str, &str)]) -> Result<Value, GhError> {
        client::real_graphql(q, vars, self.env.clone()).await
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        unreachable!("the sweep only uses graphql")
    }
    async fn my_teams(&self, _page: u32) -> Result<Value, GhError> {
        unreachable!("the sweep only uses graphql")
    }
}

#[tokio::test]
async fn s4_clause1_fake_gh_on_path_sees_no_call_when_world_unchanged() {
    let t = seed("path", 2);
    discovery_run(&t.db, RUN, None);
    present(&t.db, &[1]);
    // PR 2 is still open on GitHub (lost involvement): the hardest case,
    // since it stays OPEN in the DB and could be refetched forever.
    let out = json!({"data": {"p0": node(&pr_id(2), &[])}});
    let fake = PathGh::new("path", &out.to_string());
    let c = PathClient { env: fake.env() };

    // Positive control: the absent PR reaches the fake gh, by id, read-only.
    let r = sweep_closures(&c, &t.db, NOW, no_recompute).await.unwrap();
    assert!(
        r.batches.iter().all(|b| b.result.is_ok()),
        "{:?}",
        r.batches
    );
    let calls = fake.calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(
        &calls[0][..4],
        ["api", "--hostname", "github.com", "graphql"]
    );
    assert!(calls[0].contains(&format!("id0={}", pr_id(2))));
    assert!(calls[0].iter().all(|a| !a.contains("mutation")));
    assert_eq!(st(&t.db, 2), "OPEN");

    // Unchanged world: the fake gh is never started again.
    sweep_closures(&c, &t.db, NOW, no_recompute).await.unwrap();
    sweep_closures(&c, &t.db, NOW, no_recompute).await.unwrap();
    assert_eq!(fake.calls().len(), 1, "{:?}", fake.calls());
}
