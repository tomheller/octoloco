//! #7, #74 (S4): the closure sweep. OPEN PRs absent from their org's
//! latest discovery are asked by node id through the by-id closure query
//! (`gh::closure`, batched, at most MAX_BATCH per query) and marked MERGED
//! / CLOSED in the DB, one transaction per batch. NotFound (deleted or
//! hidden, FORBIDDEN / SAML included) and NotPullRequest never close a PR.
//! Behaviour is proven with a counting fake `GhClient` (it implements
//! `graphql_partial`; `graphql` is unreachable) and, for the partial body
//! and "no gh call", with a logging fake `gh` first on PATH behind the real
//! client (`real_graphql_partial`).

use super::detail_test_support::{Seen, T1, TempDb, discover, pr_id, temp_db};
use super::sweep::*;
use crate::db::sync_state::{SyncStateRow, is_error_code};
use crate::db::{Db, DbError, DbResult};
use crate::gh::client::{self, GhClient};
use crate::gh::closure::{alias, closure_query};
use crate::gh::detail::MAX_BATCH;
use crate::gh::error::GhError;
use rusqlite::Transaction;
use rusqlite::types::Value as SqlValue;
use serde_json::{Value, json};
use std::collections::HashMap;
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
/// gh text that must never reach `sync_state`.
const SAML_TEXT: &str = "Resource protected by organization SAML enforcement. \
     You must grant your OAuth token access to this organization.";
const GONE_TEXT: &str = "Could not resolve to a node with the global id";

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

/// What the by-id closure query says about one PR.
#[derive(Clone, Copy, Debug)]
enum Remote {
    /// state OPEN: still open (the user lost involvement).
    Open,
    Closed(&'static str),
    /// state MERGED; GitHub sets `closedAt` (here equal to `mergedAt`).
    Merged(&'static str),
    /// null node + NOT_FOUND error: deleted.
    Gone,
    /// null node + FORBIDDEN error: hidden (org SAML/SSO, lost access).
    Hidden,
    /// The id now resolves to an Issue.
    Issue,
}

/// How a call holding a failing id fails.
#[derive(Clone, Debug)]
enum Fault {
    /// The client errs (gh exit, network, auth).
    Err(GhError),
    /// GitHub answers this body (e.g. a rate-limit `errors` entry).
    Body(Value),
}

fn rate_limit_body() -> Value {
    json!({"data": null, "errors": [{"type": "RATE_LIMITED",
        "message": "API rate limit exceeded for user ID 1."}]})
}

/// One alias's data and its per-node error, as GitHub answers it.
fn answer(id: &str, i: usize, r: Remote) -> (Value, Option<Value>) {
    let pr = |state: &str, merged: bool, merged_at: Option<&str>, closed_at: Option<&str>| {
        json!({"__typename": "PullRequest", "id": id, "state": state,
            "merged": merged, "mergedAt": merged_at, "closedAt": closed_at})
    };
    match r {
        Remote::Open => (pr("OPEN", false, None, None), None),
        Remote::Closed(at) => (pr("CLOSED", false, None, Some(at)), None),
        Remote::Merged(at) => (pr("MERGED", true, Some(at), Some(at)), None),
        Remote::Gone => (
            Value::Null,
            Some(json!({"type": "NOT_FOUND", "path": [alias(i)],
                "message": format!("{GONE_TEXT} of '{id}'.")})),
        ),
        Remote::Hidden => (
            Value::Null,
            Some(json!({"type": "FORBIDDEN", "path": [alias(i)], "message": SAML_TEXT})),
        ),
        Remote::Issue => (json!({"__typename": "Issue", "id": id}), None),
    }
}

/// The full response body for `ids` as `remote` describes them (absent ->
/// still open).
fn body(ids: &[String], remote: &HashMap<String, Remote>) -> Value {
    let mut data = serde_json::Map::new();
    let mut errors = Vec::new();
    for (i, id) in ids.iter().enumerate() {
        let (d, e) = answer(id, i, remote.get(id).copied().unwrap_or(Remote::Open));
        data.insert(alias(i), d);
        errors.extend(e);
    }
    let mut v = json!({ "data": data });
    if !errors.is_empty() {
        v["errors"] = Value::Array(errors);
    }
    v
}

/// Runs once, inside the first gh call (simulates a concurrent writer).
type Race = Box<dyn FnOnce() + Send>;

/// Answers by-id closure queries from `remote`, records the ids of every
/// call, fails any call holding a `faults` id.
#[derive(Default)]
struct CountingGh {
    remote: HashMap<String, Remote>,
    faults: Mutex<HashMap<String, Fault>>,
    calls: Mutex<Vec<Vec<String>>>,
    race: Mutex<Option<Race>>,
}

impl CountingGh {
    fn with(prs: &[(u64, Remote)]) -> Self {
        CountingGh {
            remote: prs.iter().map(|(n, r)| (pr_id(*n), *r)).collect(),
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
        self.fault(
            id,
            Fault::Err(GhError::Network("fake batch failure".into())),
        );
    }
    fn fault(&self, id: String, f: Fault) {
        self.faults.lock().unwrap().insert(id, f);
    }
    fn heal(&self) {
        self.faults.lock().unwrap().clear();
    }
}

impl GhClient for CountingGh {
    async fn auth_status(&self) -> Result<String, GhError> {
        unreachable!("the sweep only uses graphql_partial")
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        unreachable!("the sweep only uses graphql_partial")
    }
    async fn graphql(&self, _q: &str, _v: &[(&str, &str)]) -> Result<Value, GhError> {
        unreachable!("the sweep only uses graphql_partial (the by-id closure query)")
    }
    async fn graphql_partial(&self, query: &str, vars: &[(&str, &str)]) -> Result<Value, GhError> {
        // Only the aliased by-id closure query is ever sent.
        assert_eq!(query, closure_query(vars.len()).unwrap());
        assert!(!query.contains("mutation") && !query.contains("timelineItems"));
        let ids: Vec<String> = (0..vars.len())
            .map(|i| {
                let k = format!("id{i}");
                vars.iter().find(|(n, _)| *n == k).unwrap().1.to_string()
            })
            .collect();
        self.calls.lock().unwrap().push(ids.clone());
        if let Some(race) = self.race.lock().unwrap().take() {
            race();
        }
        let fault = {
            let f = self.faults.lock().unwrap();
            ids.iter().find_map(|i| f.get(i).cloned())
        };
        match fault {
            Some(Fault::Err(e)) => Err(e),
            Some(Fault::Body(v)) => Ok(v),
            None => Ok(body(&ids, &self.remote)),
        }
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        unreachable!("the sweep only uses graphql_partial")
    }
    async fn my_teams(&self, _page: u32) -> Result<Value, GhError> {
        unreachable!("the sweep only uses graphql_partial")
    }
}

/// PR `n`'s sweep marker.
fn marker(db: &Db, n: u64) -> Option<SyncStateRow> {
    db.sync_state(&sweep_scope(&pr_id(n))).unwrap()
}

/// The run-level sweep row's `last_error`.
fn run_error(db: &Db) -> Option<String> {
    db.sync_state(SWEEP_RUN_SCOPE)
        .unwrap()
        .and_then(|r| r.last_error)
}

/// Every stored row of every table, except the run-level sweep row.
fn snapshot(db: &Db) -> Vec<(String, Vec<Vec<SqlValue>>)> {
    db.read(|c| {
        let mut t = c.prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table'
               AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )?;
        let names: Vec<String> = t.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
        let mut out = Vec::new();
        for name in names {
            let mut s = c.prepare(&format!("SELECT * FROM \"{name}\" ORDER BY 1"))?;
            let n = s.column_count();
            let rows: Vec<Vec<SqlValue>> = s
                .query_map([], |r| (0..n).map(|i| r.get::<_, SqlValue>(i)).collect())?
                .collect::<Result<_, _>>()?;
            let rows = rows
                .into_iter()
                .filter(|r| {
                    !(name == "sync_state"
                        && r.first() == Some(&SqlValue::Text(SWEEP_RUN_SCOPE.into())))
                })
                .collect();
            out.push((name, rows));
        }
        Ok(out)
    })
    .unwrap()
}

/// No `sync_state.last_error` holds anything but an allow-listed code,
/// and none holds gh text.
fn assert_codes_only(db: &Db) {
    for r in db.sync_states().unwrap() {
        if let Some(e) = &r.last_error {
            assert!(is_error_code(e), "{}: {e:?}", r.scope);
            for text in ["SAML", "resolve", "rate limit", "Resource", "fake"] {
                assert!(!e.contains(text), "{}: gh text stored: {e:?}", r.scope);
            }
        }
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
    // #74: the closure query reports state directly. PR 5 was closed then
    // reopened (the old timeline case): GitHub's state for it is OPEN.
    let gh = CountingGh::with(&[
        (3, Remote::Merged(MERGED_AT)),
        (4, Remote::Closed(CLOSED_AT)),
        (5, Remote::Open),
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
            still_open: 1,
            unverifiable: 0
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
    let gh = CountingGh::with(&[
        (1, Remote::Merged(MERGED_AT)),
        (4, Remote::Closed(CLOSED_AT)),
    ]);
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
    let gh = CountingGh::with(&[(6, Remote::Closed(CLOSED_AT))]);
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
    let all: Vec<(u64, Remote)> = (1..=23).map(|n| (n, Remote::Merged(MERGED_AT))).collect();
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
    let gh = CountingGh::with(&[
        (1, Remote::Closed(CLOSED_AT)),
        (2, Remote::Closed(CLOSED_AT)),
    ]);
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
    let all: Vec<(u64, Remote)> = (1..=25).map(|n| (n, Remote::Closed(CLOSED_AT))).collect();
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
    let gh = CountingGh::with(&[
        (1, Remote::Merged(MERGED_AT)),
        (2, Remote::Closed(CLOSED_AT)),
    ]);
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
    let gh = CountingGh::with(&[(2, Remote::Merged(MERGED_AT))]);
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
    let all: Vec<(u64, Remote)> = (1..=12).map(|n| (n, Remote::Merged(MERGED_AT))).collect();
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

/// #74 replaced the timeline read (`closure_of`) with the by-id closure
/// query. The scenarios the old timeline test pinned must end in the same
/// stored states: for each timeline history, GitHub's `state` field for
/// that history is what the query returns.
#[tokio::test]
async fn s4_clause1_timeline_scenarios_end_in_the_same_states_via_closure_query() {
    // (timeline history the #7 test used, what the query reports, final
    // (state, merged_at, closed_at) the #7 test expected).
    type Want = (&'static str, Option<&'static str>, Option<&'static str>);
    let cases: [(&str, Remote, Want); 5] = [
        ("no events", Remote::Open, ("OPEN", None, None)),
        (
            "closed",
            Remote::Closed(CLOSED_AT),
            ("CLOSED", None, Some(CLOSED_AT)),
        ),
        ("closed, reopened", Remote::Open, ("OPEN", None, None)),
        // A merge is terminal: MERGED beats any CLOSED event.
        (
            "merged, closed",
            Remote::Merged(MERGED_AT),
            ("MERGED", Some(MERGED_AT), Some(MERGED_AT)),
        ),
        (
            "closed, reopened, merged",
            Remote::Merged(MERGED_AT),
            ("MERGED", Some(MERGED_AT), Some(MERGED_AT)),
        ),
    ];
    let t = seed("timeline-eq", cases.len() as u64);
    discovery_run(&t.db, RUN, None);
    let remote: Vec<(u64, Remote)> = cases
        .iter()
        .enumerate()
        .map(|(i, (_, r, _))| (i as u64 + 1, *r))
        .collect();
    let gh = CountingGh::with(&remote);
    sweep(&gh, &t.db).await;
    for (i, (history, _, (st_, m, c))) in cases.iter().enumerate() {
        assert_eq!(
            state(&t.db, i as u64 + 1),
            (st_.to_string(), m.map(String::from), c.map(String::from)),
            "{history}"
        );
    }
}

// ---- fake `gh` on PATH behind the real client ---------------------------

/// A fake `gh` first on an injected PATH: appends each argv (one arg per
/// line, then `--END--`) to `calls.log`, records the proxy / token
/// variables it saw to `env.log`, prints `out.json` on stdout and
/// `err.txt` on stderr and exits with `code` (gh exits 1 on a GraphQL
/// error body). The child gets a fake token and a dead proxy, never
/// NO_PROXY, so nothing could reach GitHub.
struct PathGh {
    dir: PathBuf,
}

impl PathGh {
    fn new(tag: &str, stdout: &str) -> Self {
        Self::exiting(tag, stdout, "", 0)
    }
    fn exiting(tag: &str, stdout: &str, stderr: &str, code: i32) -> Self {
        let dir =
            std::env::temp_dir().join(format!("octoloco-sweep-gh-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("out.json"), stdout).unwrap();
        std::fs::write(dir.join("err.txt"), stderr).unwrap();
        let script = format!(
            "#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\" >> '{d}/calls.log'; done\n\
             printf '%s\\n' --END-- >> '{d}/calls.log'\n\
             printf '%s\\n' \"${{NO_PROXY-<unset>}}\" \"${{no_proxy-<unset>}}\" \
             \"${{HTTPS_PROXY-<unset>}}\" \"${{GH_TOKEN-<unset>}}\" > '{d}/env.log'\n\
             cat '{d}/out.json'\ncat '{d}/err.txt' >&2\nexit {code}\n",
            d = dir.display()
        );
        let gh = dir.join("gh");
        std::fs::write(&gh, script).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        PathGh { dir }
    }
    fn env(&self) -> HashMap<OsString, OsString> {
        let env: HashMap<OsString, OsString> = [
            ("PATH", format!("{}:/usr/bin:/bin", self.dir.display())),
            ("GH_TOKEN", "fake-token-not-real".into()),
            ("HTTPS_PROXY", "http://127.0.0.1:9".into()),
            ("HTTP_PROXY", "http://127.0.0.1:9".into()),
        ]
        .into_iter()
        .map(|(k, v)| (OsString::from(k), OsString::from(v)))
        .collect();
        assert!(!env.keys().any(|k| k.eq_ignore_ascii_case("NO_PROXY")));
        env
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
    /// NO_PROXY, no_proxy, HTTPS_PROXY, GH_TOKEN as the last child saw them.
    fn child_env(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("env.log"))
            .unwrap()
            .lines()
            .map(String::from)
            .collect()
    }
}

impl Drop for PathGh {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The real graphql_partial path (allow-list, host pin, env policy, spawn,
/// the exit-1 GraphQL body handling) with only the parent environment
/// injected, so `gh` resolves to the fake.
struct PathClient {
    env: HashMap<OsString, OsString>,
}

impl GhClient for PathClient {
    async fn auth_status(&self) -> Result<String, GhError> {
        unreachable!("the sweep only uses graphql_partial")
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        unreachable!("the sweep only uses graphql_partial")
    }
    async fn graphql(&self, _q: &str, _v: &[(&str, &str)]) -> Result<Value, GhError> {
        unreachable!("the sweep only uses graphql_partial")
    }
    async fn graphql_partial(&self, q: &str, vars: &[(&str, &str)]) -> Result<Value, GhError> {
        client::real_graphql_partial(q, vars, self.env.clone()).await
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        unreachable!("the sweep only uses graphql_partial")
    }
    async fn my_teams(&self, _page: u32) -> Result<Value, GhError> {
        unreachable!("the sweep only uses graphql_partial")
    }
}

/// Read-only by-id closure query, sent through `gh api graphql`.
fn assert_read_only_closure_call(argv: &[String]) {
    assert_eq!(&argv[..4], ["api", "--hostname", "github.com", "graphql"]);
    assert!(argv.iter().all(|a| !a.contains("mutation")), "{argv:?}");
    assert!(
        argv.iter().all(|a| !a.contains("timelineItems")),
        "{argv:?}"
    );
    assert!(
        argv.iter()
            .any(|a| a.contains("... on PullRequest { state merged mergedAt closedAt }"))
    );
}

#[tokio::test]
async fn s4_clause1_fake_gh_on_path_sees_no_call_when_world_unchanged() {
    let t = seed("path", 2);
    discovery_run(&t.db, RUN, None);
    present(&t.db, &[1]);
    // PR 2 is still open on GitHub (lost involvement): the hardest case,
    // since it stays OPEN in the DB and could be refetched forever.
    let out = body(&[pr_id(2)], &HashMap::new());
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
    assert_read_only_closure_call(&calls[0]);
    assert!(calls[0].contains(&format!("id0={}", pr_id(2))));
    assert_eq!(st(&t.db, 2), "OPEN");

    // Unchanged world: the fake gh is never started again.
    sweep_closures(&c, &t.db, NOW, no_recompute).await.unwrap();
    sweep_closures(&c, &t.db, NOW, no_recompute).await.unwrap();
    assert_eq!(fake.calls().len(), 1, "{:?}", fake.calls());
}

// --- S4 clause 1 (#74): state and merged/closed times come directly from the by-id closure query; a failing chunk does not stop the others ---

#[tokio::test]
async fn s4_74_clause1_found_open_closed_merged_states_and_times_land() {
    let t = seed("74c1-states", 4);
    discovery_run(&t.db, RUN, None);
    let gh = CountingGh::with(&[
        (1, Remote::Open),
        (2, Remote::Closed(CLOSED_AT)),
        (3, Remote::Merged(MERGED_AT)),
    ]);
    // PR 4 is absent from `remote`: the query says OPEN.
    let r = sweep(&gh, &t.db).await;
    assert_eq!(gh.calls().len(), 1, "one closure query");
    assert_eq!(
        r.swept(),
        Swept {
            merged: 1,
            closed: 1,
            still_open: 2,
            unverifiable: 0
        }
    );
    assert_eq!(state(&t.db, 1), ("OPEN".into(), None, None));
    assert_eq!(
        state(&t.db, 2),
        ("CLOSED".into(), None, Some(CLOSED_AT.into()))
    );
    // MERGED is never stored as CLOSED, and both times are stored.
    assert_eq!(
        state(&t.db, 3),
        (
            "MERGED".into(),
            Some(MERGED_AT.into()),
            Some(MERGED_AT.into())
        )
    );
    assert_eq!(st(&t.db, 4), "OPEN");
    for n in 1..=4 {
        let m = marker(&t.db, n).expect("swept");
        assert_eq!(m.cursor.as_deref(), Some(RUN), "PR {n}");
        assert_eq!(m.last_error, None, "PR {n}");
        assert_eq!(m.last_success.as_deref(), Some(NOW), "PR {n}");
    }
    assert_eq!(run_error(&t.db), None);
    assert!(
        t.db.sync_state(SWEEP_RUN_SCOPE)
            .unwrap()
            .unwrap()
            .last_success
            .is_some()
    );
}

#[tokio::test]
async fn s4_74_clause1_merged_times_come_from_the_query_not_a_guess() {
    // GitHub's closedAt for a merged PR is its own field; it is stored as
    // reported (here deliberately different from mergedAt).
    let t = seed("74c1-times", 1);
    discovery_run(&t.db, RUN, None);
    let fake_body = json!({"data": {"c0": {"__typename": "PullRequest", "id": pr_id(1),
        "state": "MERGED", "merged": true, "mergedAt": MERGED_AT, "closedAt": CLOSED_AT}}});
    let gh = CountingGh::default();
    gh.fault(pr_id(1), Fault::Body(fake_body));
    let r = sweep(&gh, &t.db).await;
    assert!(r.batches[0].result.is_ok(), "{:?}", r.batches);
    assert_eq!(
        state(&t.db, 1),
        (
            "MERGED".into(),
            Some(MERGED_AT.into()),
            Some(CLOSED_AT.into())
        )
    );
}

#[tokio::test]
async fn s4_74_clause1_only_a_row_still_open_changes_state() {
    // A concurrent writer stores PR 1 as MERGED while the query is in
    // flight; the sweep's (stale) CLOSED answer must not overwrite it.
    let t = seed("74c1-guard", 2);
    discovery_run(&t.db, RUN, None);
    let gh = CountingGh::with(&[
        (1, Remote::Closed(CLOSED_AT)),
        (2, Remote::Closed(CLOSED_AT)),
    ]);
    let file: String =
        t.db.read(|c| Ok(c.query_row("PRAGMA database_list", [], |r| r.get(2))?))
            .unwrap();
    *gh.race.lock().unwrap() = Some(Box::new(move || {
        // A second writer on the same file (the sweep holds no lock while
        // the query is in flight).
        let c = rusqlite::Connection::open(&file).unwrap();
        c.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
        c.execute(
            "UPDATE pull_request SET state = 'MERGED', merged_at = ?2, closed_at = ?2
             WHERE node_id = ?1",
            rusqlite::params![pr_id(1), MERGED_AT],
        )
        .unwrap();
    }));
    sweep(&gh, &t.db).await;
    assert_eq!(
        state(&t.db, 1),
        (
            "MERGED".into(),
            Some(MERGED_AT.into()),
            Some(MERGED_AT.into())
        ),
        "a non-OPEN row is never rewritten"
    );
    assert_eq!(st(&t.db, 2), "CLOSED");
}

#[tokio::test]
async fn s4_74_clause1_failing_chunk_of_23_does_not_stop_the_others() {
    // 23 ids -> chunks of 10/10/3; the middle chunk is rate limited.
    let t = seed("74c1-chunks", 23);
    discovery_run(&t.db, RUN, None);
    let all: Vec<(u64, Remote)> = (1..=23).map(|n| (n, Remote::Merged(MERGED_AT))).collect();
    let gh = CountingGh::with(&all);
    let order: Vec<String> =
        t.db.read(absent_open_prs)
            .unwrap()
            .into_iter()
            .map(|a| a.node_id)
            .collect();
    gh.fault(order[MAX_BATCH + 4].clone(), Fault::Body(rate_limit_body()));
    let r = sweep(&gh, &t.db).await;
    let sizes: Vec<usize> = gh.calls().iter().map(Vec::len).collect();
    assert_eq!(
        sizes,
        vec![MAX_BATCH, MAX_BATCH, 3],
        "every chunk is still sent"
    );
    assert!(r.batches[0].result.is_ok());
    assert!(matches!(
        r.batches[1].result,
        Err(super::detail::DetailSyncError::Gh(
            GhError::RateLimited { .. }
        ))
    ));
    assert!(r.batches[2].result.is_ok());
    assert_eq!(r.swept().merged, 13);
    let failed = r.batches[1].ids.clone();
    for id in &order {
        let n = num(id);
        if failed.contains(id) {
            assert_eq!(st(&t.db, n), "OPEN", "{id}");
            assert!(
                marker(&t.db, n).is_none(),
                "failed chunk gets no marker: {id}"
            );
        } else {
            assert_eq!(st(&t.db, n), "MERGED", "{id}");
            assert!(marker(&t.db, n).is_some(), "{id}");
        }
    }
    assert_eq!(run_error(&t.db).as_deref(), Some("RateLimited"));
    // Next sweep: exactly the failed chunk is asked again, and lands.
    gh.heal();
    gh.reset();
    let r2 = sweep(&gh, &t.db).await;
    assert_eq!(gh.fetched(), nums(&failed));
    assert!(r2.batches.iter().all(|b| b.result.is_ok()));
    for n in 1..=23 {
        assert_eq!(st(&t.db, n), "MERGED");
    }
    assert_eq!(run_error(&t.db), None, "a clean sweep clears the run error");
}

#[tokio::test]
async fn s4_74_clause1_invalid_ids_are_skipped_and_never_sent() {
    let t = seed("74c1-bad", 3);
    discovery_run(&t.db, RUN, None);
    let bad = ["PR bad;id--x", "PR_$(rm -rf)"];
    t.db.write(|c| {
        for (i, b) in bad.iter().enumerate() {
            c.execute(
                "INSERT INTO pull_request (node_id, repo_id, number, title, url, state,
                     created_at, remote_updated_at, summary_fetched_at)
                 SELECT ?1, repo_id, ?3, 't', 'https://github.com/acme/widgets/pull/9',
                     'OPEN', created_at, remote_updated_at, ?2 FROM pull_request LIMIT 1",
                rusqlite::params![b, OLD, 900 + i as i64],
            )?;
        }
        Ok(())
    })
    .unwrap();
    let gh = CountingGh::with(&[(1, Remote::Closed(CLOSED_AT)), (2, Remote::Gone)]);
    let r = sweep(&gh, &t.db).await;
    let mut skipped = r.skipped.clone();
    skipped.sort();
    let mut want: Vec<String> = bad.iter().map(|b| b.to_string()).collect();
    want.sort();
    assert_eq!(skipped, want);
    let sent = gh.calls().concat();
    assert!(sent.iter().all(|i| !bad.contains(&i.as_str())), "{sent:?}");
    assert_eq!(gh.fetched(), vec![1, 2, 3]);
    assert_eq!(st(&t.db, 1), "CLOSED");
    for b in bad {
        let s: String =
            t.db.read(|c| {
                Ok(c.query_row(
                    "SELECT state FROM pull_request WHERE node_id = ?1",
                    [b],
                    |r| r.get(0),
                )?)
            })
            .unwrap();
        assert_eq!(s, "OPEN");
    }
}

#[tokio::test]
async fn s4_74_clause1_partial_body_through_the_real_runner() {
    // gh exits 1 on a GraphQL error body; graphql_partial still hands the
    // body (data + per-node errors) to the closure parser.
    let t = seed("74c1-path", 5);
    discovery_run(&t.db, RUN, None);
    // Selection order is node id order here (equal remote_updated_at).
    let ids: Vec<String> = (1..=5).map(pr_id).collect();
    let remote: HashMap<String, Remote> = [
        (pr_id(1), Remote::Hidden),
        (pr_id(2), Remote::Merged(MERGED_AT)),
        (pr_id(3), Remote::Gone),
        (pr_id(4), Remote::Closed(CLOSED_AT)),
        (pr_id(5), Remote::Issue),
    ]
    .into_iter()
    .collect();
    let out = body(&ids, &remote);
    assert_eq!(out["errors"].as_array().unwrap().len(), 2);
    let fake = PathGh::exiting(
        "74c1-path",
        &out.to_string(),
        &format!("gh: {SAML_TEXT}\n"),
        1,
    );
    let c = PathClient { env: fake.env() };
    let r = sweep_closures(&c, &t.db, NOW, no_recompute).await.unwrap();
    assert!(
        r.batches.iter().all(|b| b.result.is_ok()),
        "{:?}",
        r.batches
    );
    let calls = fake.calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_read_only_closure_call(&calls[0]);
    for (i, id) in ids.iter().enumerate() {
        assert!(calls[0].contains(&format!("id{i}={id}")), "{calls:?}");
    }
    let env = fake.child_env();
    assert_eq!(env[0], "<unset>", "NO_PROXY never set");
    assert_eq!(env[2], "http://127.0.0.1:9");
    assert_eq!(env[3], "fake-token-not-real");

    assert_eq!(
        r.swept(),
        Swept {
            merged: 1,
            closed: 1,
            still_open: 0,
            unverifiable: 3
        }
    );
    assert_eq!(state(&t.db, 1), ("OPEN".into(), None, None), "hidden");
    assert_eq!(
        state(&t.db, 2),
        (
            "MERGED".into(),
            Some(MERGED_AT.into()),
            Some(MERGED_AT.into())
        )
    );
    assert_eq!(state(&t.db, 3), ("OPEN".into(), None, None), "deleted");
    assert_eq!(
        state(&t.db, 4),
        ("CLOSED".into(), None, Some(CLOSED_AT.into()))
    );
    assert_eq!(state(&t.db, 5), ("OPEN".into(), None, None), "not a PR");
    assert_eq!(
        marker(&t.db, 1).unwrap().last_error.as_deref(),
        Some(UNVERIFIABLE_NOT_FOUND)
    );
    assert_eq!(
        marker(&t.db, 3).unwrap().last_error.as_deref(),
        Some(UNVERIFIABLE_NOT_FOUND)
    );
    assert_eq!(
        marker(&t.db, 5).unwrap().last_error.as_deref(),
        Some(UNVERIFIABLE_NOT_PR)
    );
    assert_codes_only(&t.db);

    // Unchanged world (hidden PRs included): the fake gh is not started again.
    sweep_closures(&c, &t.db, NOW, no_recompute).await.unwrap();
    assert_eq!(fake.calls().len(), 1, "{:?}", fake.calls());
}

// --- S4 clause 2 (#74): NotFound / NotPullRequest never marks a PR closed or merged; it stays OPEN, is recorded unverifiable with an error code only, and is retried later without blocking its batch-mates ---

#[tokio::test]
async fn s4_74_clause2_not_found_and_hidden_stay_open_and_are_recorded_unverifiable() {
    let t = seed("74c2-nf", 2);
    discovery_run(&t.db, RUN, None);
    let gh = CountingGh::with(&[(1, Remote::Gone), (2, Remote::Hidden)]);
    let r = sweep(&gh, &t.db).await;
    assert!(
        r.batches[0].result.is_ok(),
        "a null node never fails its batch"
    );
    assert_eq!(r.swept().unverifiable, 2);
    assert_eq!(r.swept().closed + r.swept().merged, 0);
    for n in [1, 2] {
        assert_eq!(state(&t.db, n), ("OPEN".into(), None, None), "PR {n}");
        let m = marker(&t.db, n).unwrap();
        assert_eq!(
            m.last_error.as_deref(),
            Some(UNVERIFIABLE_NOT_FOUND),
            "PR {n}"
        );
        assert_eq!(m.last_success, None, "never verified");
    }
    assert_eq!(run_error(&t.db), None, "per-PR, not a batch error");
    assert_codes_only(&t.db);
}

#[tokio::test]
async fn s4_74_clause2_not_a_pull_request_stays_open_and_is_recorded_unverifiable() {
    let t = seed("74c2-npr", 1);
    discovery_run(&t.db, RUN, None);
    let gh = CountingGh::with(&[(1, Remote::Issue)]);
    let r = sweep(&gh, &t.db).await;
    assert!(r.batches[0].result.is_ok());
    assert_eq!(r.swept().unverifiable, 1);
    assert_eq!(state(&t.db, 1), ("OPEN".into(), None, None));
    assert_eq!(
        marker(&t.db, 1).unwrap().last_error.as_deref(),
        Some(UNVERIFIABLE_NOT_PR)
    );
    assert_codes_only(&t.db);
}

#[tokio::test]
async fn s4_74_clause2_mixed_batch_stores_found_ones_and_keeps_unverifiable_open() {
    let t = seed("74c2-mixed", 6);
    discovery_run(&t.db, RUN, None);
    let gh = CountingGh::with(&[
        (1, Remote::Merged(MERGED_AT)),
        (2, Remote::Gone),
        (3, Remote::Closed(CLOSED_AT)),
        (4, Remote::Hidden),
        (5, Remote::Issue),
        (6, Remote::Open),
    ]);
    let hook: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let recompute = |_: &Transaction, ids: &[String]| -> DbResult<()> {
        hook.lock().unwrap().extend_from_slice(ids);
        Ok(())
    };
    let r = sweep_closures(&gh, &t.db, NOW, recompute).await.unwrap();
    assert_eq!(gh.calls().len(), 1, "one batch");
    assert!(r.batches[0].result.is_ok());
    assert_eq!(
        r.swept(),
        Swept {
            merged: 1,
            closed: 1,
            still_open: 1,
            unverifiable: 3
        }
    );
    assert_eq!(st(&t.db, 1), "MERGED");
    assert_eq!(st(&t.db, 3), "CLOSED");
    for n in [2, 4, 5, 6] {
        assert_eq!(state(&t.db, n), ("OPEN".into(), None, None), "PR {n}");
    }
    // The recompute hook gets the found PRs (rows that may have changed).
    let mut got = nums(&hook.into_inner().unwrap());
    got.sort();
    assert_eq!(got, vec![1, 3, 6]);
    assert_codes_only(&t.db);
}

#[tokio::test]
async fn s4_74_clause2_unverifiable_is_retried_once_per_discovery_run_not_hot_looped() {
    // Retry policy: the marker's cursor is the discovery run it was checked
    // against, so a later sweep re-asks only after a newer discovery that
    // again misses the PR; never on every sweep.
    let t = seed("74c2-retry", 3);
    discovery_run(&t.db, RUN, None);
    let mut gh = CountingGh::with(&[
        (1, Remote::Hidden),
        (2, Remote::Merged(MERGED_AT)),
        (3, Remote::Gone),
    ]);
    sweep(&gh, &t.db).await;
    assert_eq!(gh.fetched(), vec![1, 2, 3]);
    assert_eq!(st(&t.db, 2), "MERGED", "batch-mate not blocked");
    assert_eq!(marker(&t.db, 1).unwrap().cursor.as_deref(), Some(RUN));
    gh.reset();
    // Same discovery run: no call at all (no hot loop).
    for _ in 0..3 {
        let r = sweep(&gh, &t.db).await;
        assert!(r.batches.is_empty());
    }
    assert!(gh.calls().is_empty(), "{:?}", gh.calls());
    // A newer discovery again misses 1 and 3: each is asked exactly once.
    discovery_run(&t.db, RUN2, None);
    // Access restored for PR 1 (SSO granted): now it is verified CLOSED.
    gh.remote.insert(pr_id(1), Remote::Closed(CLOSED_AT));
    sweep(&gh, &t.db).await;
    sweep(&gh, &t.db).await;
    assert_eq!(gh.fetched(), vec![1, 3]);
    assert_eq!(st(&t.db, 1), "CLOSED");
    let m1 = marker(&t.db, 1).unwrap();
    assert_eq!((m1.cursor.as_deref(), m1.last_error), (Some(RUN2), None));
    assert_eq!(st(&t.db, 3), "OPEN", "still not found: still OPEN");
    let m3 = marker(&t.db, 3).unwrap();
    assert_eq!(m3.cursor.as_deref(), Some(RUN2));
    assert_eq!(m3.last_error.as_deref(), Some(UNVERIFIABLE_NOT_FOUND));
}

#[test]
fn s4_74_clause2_unverifiable_codes_pass_the_db_allow_list() {
    for c in [UNVERIFIABLE_NOT_FOUND, UNVERIFIABLE_NOT_PR] {
        assert!(is_error_code(c), "{c}");
    }
}

// --- S4 clause 3 (#74): a batch-level error (rate limit, auth, parse, network) records its code in sync_state and keeps all stored data ---

#[tokio::test]
async fn s4_74_clause3_batch_errors_record_their_code_and_keep_all_data() {
    let cases: [(&str, Fault, &str); 5] = [
        ("rl-body", Fault::Body(rate_limit_body()), "RateLimited"),
        (
            "rl-err",
            Fault::Err(GhError::RateLimited { reset: 0 }),
            "RateLimited",
        ),
        (
            "auth",
            Fault::Err(GhError::NotAuthenticated),
            "NotAuthenticated",
        ),
        ("parse", Fault::Body(json!({"data": {"zz": null}})), "Parse"),
        (
            "net",
            Fault::Err(GhError::Network("connect: 127.0.0.1:9 refused".into())),
            "Network",
        ),
    ];
    for (tag, fault, code) in cases {
        let t = seed(&format!("74c3-{tag}"), 3);
        discovery_run(&t.db, RUN, None);
        present(&t.db, &[1]);
        // Local state and an earlier unverifiable marker must survive too.
        t.db.write(|c| {
            c.execute(
                "INSERT INTO pr_local_state (pr_id, disposition, pinned, note)
                 VALUES (?1, 'SNOOZED', 1, 'mine')",
                [pr_id(2)],
            )?;
            Ok(())
        })
        .unwrap();
        let before = snapshot(&t.db);
        let gh = CountingGh::with(&[
            (2, Remote::Merged(MERGED_AT)),
            (3, Remote::Closed(CLOSED_AT)),
        ]);
        gh.fault(pr_id(2), fault);
        let r = sweep(&gh, &t.db).await;
        assert_eq!(r.batches.len(), 1, "{tag}");
        assert!(r.batches[0].result.is_err(), "{tag}");
        assert_eq!(run_error(&t.db).as_deref(), Some(code), "{tag}");
        assert_eq!(snapshot(&t.db), before, "{tag}: stored data unchanged");
        assert_codes_only(&t.db);
        // The PRs are asked again next sweep (no marker was written).
        gh.heal();
        gh.reset();
        sweep(&gh, &t.db).await;
        assert_eq!(gh.fetched(), vec![2, 3], "{tag}");
        assert_eq!(st(&t.db, 2), "MERGED", "{tag}");
        assert_eq!(run_error(&t.db), None, "{tag}");
    }
}

#[tokio::test]
async fn s4_74_clause3_db_failure_records_database_code_and_rolls_back() {
    let t = seed("74c3-db", 2);
    discovery_run(&t.db, RUN, None);
    let before = snapshot(&t.db);
    let gh = CountingGh::with(&[(1, Remote::Merged(MERGED_AT)), (2, Remote::Gone)]);
    let fail = |_: &Transaction, _: &[String]| -> DbResult<()> {
        Err(DbError::InvalidSyncErrorCode("boom".into()))
    };
    let r = sweep_closures(&gh, &t.db, NOW, fail).await.unwrap();
    assert!(r.batches[0].result.is_err());
    assert_eq!(run_error(&t.db).as_deref(), Some("Database"));
    assert_eq!(snapshot(&t.db), before, "the batch rolled back whole");
}

#[tokio::test]
async fn s4_74_clause3_rate_limit_through_the_real_runner_records_the_code_only() {
    // gh exits 1 with a rate-limit message on stderr and no body.
    let t = seed("74c3-path", 2);
    discovery_run(&t.db, RUN, None);
    let before = snapshot(&t.db);
    let fake = PathGh::exiting(
        "74c3-path",
        "",
        "gh: API rate limit exceeded for user ID 1. (HTTP 403)\n",
        1,
    );
    let c = PathClient { env: fake.env() };
    let r = sweep_closures(&c, &t.db, NOW, no_recompute).await.unwrap();
    assert_eq!(fake.calls().len(), 1);
    assert!(r.batches[0].result.is_err(), "{:?}", r.batches);
    assert_eq!(run_error(&t.db).as_deref(), Some("RateLimited"));
    assert_eq!(snapshot(&t.db), before);
    assert_codes_only(&t.db);
}

// ---- #62 seeding: more orgs, repos and PRs -------------------------------

/// A discovery run of a later time than `RUN2`.
const RUN3: &str = "2026-11-18T11:30:00Z";

/// Adds org `id` (`login`) under account 1, enabled.
fn add_org(db: &Db, id: i64, login: &str) {
    db.write(|c| {
        c.execute(
            "INSERT INTO org (id, account_id, login, enabled) VALUES (?1, 1, ?2, 1)",
            rusqlite::params![id, login],
        )?;
        Ok(())
    })
    .unwrap();
}

/// Adds repo `id` named `org_login/name` under org `org`.
fn add_repo(db: &Db, id: i64, org: i64, full_name: &str, ignored: bool, archived: bool) {
    let name = full_name.split('/').nth(1).unwrap();
    db.write(|c| {
        c.execute(
            "INSERT INTO repo (id, node_id, org_id, name, full_name, is_ignored, is_archived)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            rusqlite::params![
                id,
                format!("R_kgDO62_{id}"),
                org,
                name,
                full_name,
                ignored,
                archived
            ],
        )?;
        Ok(())
    })
    .unwrap();
}

/// The id of the seeded `acme/widgets` repo.
fn widgets(db: &Db) -> i64 {
    db.read(|c| {
        Ok(c.query_row(
            "SELECT id FROM repo WHERE full_name = 'acme/widgets'",
            [],
            |r| r.get(0),
        )?)
    })
    .unwrap()
}

/// Adds OPEN PR `n` to repo `repo`, stamped by the older run (absent from
/// any later discovery).
fn add_pr(db: &Db, n: u64, repo: i64) {
    db.write(|c| {
        c.execute(
            "INSERT INTO pull_request (node_id, repo_id, number, title, url, state,
                 created_at, remote_updated_at, summary_fetched_at)
             SELECT ?1, ?2, ?3, 't', 'https://github.com/' || full_name || '/pull/' || ?3,
                 'OPEN', '2026-10-01T00:00:00Z', ?4, ?5 FROM repo WHERE id = ?2",
            rusqlite::params![pr_id(n), repo, n as i64, T1, OLD],
        )?;
        Ok(())
    })
    .unwrap();
}

fn set_repo_flag(db: &Db, repo: i64, column: &str, on: bool) {
    // `column` is one of two fixed names, never input.
    assert!(column == "is_ignored" || column == "is_archived");
    db.write(|c| {
        c.execute(
            &format!("UPDATE repo SET {column} = ?2 WHERE id = ?1"),
            rusqlite::params![repo, on],
        )?;
        Ok(())
    })
    .unwrap();
}

/// Records a discovery run of org `login`.
fn org_run(db: &Db, login: &str, started: &str, error: Option<&str>) {
    db.record_sync_run(&discovery_scope(login), started, NOW, error)
        .unwrap();
}

fn selected(db: &Db) -> Vec<u64> {
    let ids: Vec<String> = db
        .read(absent_open_prs)
        .unwrap()
        .into_iter()
        .map(|a| a.node_id)
        .collect();
    nums(&ids)
}

/// Inside the first gh call, a concurrent writer stores PR `n` as CLOSED
/// at `closed_at` (merged_at cleared).
fn race_close(gh: &CountingGh, db: &Db, n: u64, closed_at: &'static str) {
    let file: String = db
        .read(|c| Ok(c.query_row("PRAGMA database_list", [], |r| r.get(2))?))
        .unwrap();
    *gh.race.lock().unwrap() = Some(Box::new(move || {
        let c = rusqlite::Connection::open(&file).unwrap();
        c.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
        let changed = c
            .execute(
                "UPDATE pull_request SET state = 'CLOSED', merged_at = NULL, closed_at = ?2
                 WHERE node_id = ?1 AND state = 'OPEN'",
                rusqlite::params![pr_id(n), closed_at],
            )
            .unwrap();
        assert_eq!(changed, 1, "the race closed an OPEN row");
    }));
}

// --- S4 clause 1 (#62): PRs in repos with is_ignored set are never selected or fetched by the closure sweep (counting fake sees no id from an ignored repo) ---

#[tokio::test]
async fn s4_62_clause1_ignored_repo_prs_never_selected_or_fetched() {
    // Org acme: widgets (PRs 1, 2), ignored widgets-old (11, 12), and the
    // look-alike widget (21). Org acme-labs: ignored widgets (31, same name
    // as acme's live repo) and live widgets-old (41, same name as acme's
    // ignored repo).
    let t = seed("62c1-ignored", 2);
    add_repo(&t.db, 10, 1, "acme/widgets-old", true, false);
    add_repo(&t.db, 11, 1, "acme/widget", false, false);
    add_org(&t.db, 2, "acme-labs");
    add_repo(&t.db, 12, 2, "acme-labs/widgets", true, false);
    add_repo(&t.db, 13, 2, "acme-labs/widgets-old", false, false);
    for (n, repo) in [(11, 10), (12, 10), (21, 11), (31, 12), (41, 13)] {
        add_pr(&t.db, n, repo);
    }
    discovery_run(&t.db, RUN, None);
    org_run(&t.db, "acme-labs", RUN, None);
    let all: Vec<(u64, Remote)> = [1, 2, 11, 12, 21, 31, 41]
        .into_iter()
        .map(|n| (n, Remote::Closed(CLOSED_AT)))
        .collect();
    let gh = CountingGh::with(&all);

    assert_eq!(
        selected(&t.db),
        vec![1, 2, 21, 41],
        "ignored never selected"
    );
    let r = sweep(&gh, &t.db).await;
    assert_eq!(gh.calls().len(), 1, "batch-mates share one query");
    assert_eq!(
        gh.fetched(),
        vec![1, 2, 21, 41],
        "no id from an ignored repo"
    );
    assert_eq!(r.swept().closed, 4);
    for n in [1, 2, 21, 41] {
        assert_eq!(st(&t.db, n), "CLOSED", "PR {n}");
    }
    for n in [11, 12, 31] {
        assert_eq!(st(&t.db, n), "OPEN", "ignored PR {n} untouched");
        assert!(marker(&t.db, n).is_none(), "ignored PR {n} has no marker");
    }

    // Un-ignored again: the next sweep picks exactly its PRs up.
    set_repo_flag(&t.db, 10, "is_ignored", false);
    gh.reset();
    sweep(&gh, &t.db).await;
    assert_eq!(gh.fetched(), vec![11, 12]);
    assert_eq!(st(&t.db, 11), "CLOSED");
    assert_eq!(st(&t.db, 31), "OPEN", "acme-labs/widgets still ignored");
}

#[tokio::test]
async fn s4_62_clause1_ignored_repo_in_full_batches_keeps_batch_mates() {
    // 25 live PRs and 5 ignored ones in the same enabled org: the live ones
    // fill batches of MAX_BATCH; no batch holds an ignored id.
    let t = seed("62c1-batches", 25);
    add_repo(&t.db, 10, 1, "acme/noisy", true, false);
    for n in 101..=105 {
        add_pr(&t.db, n, 10);
    }
    discovery_run(&t.db, RUN, None);
    let all: Vec<(u64, Remote)> = (1..=25)
        .chain(101..=105)
        .map(|n| (n, Remote::Merged(MERGED_AT)))
        .collect();
    let gh = CountingGh::with(&all);
    sweep(&gh, &t.db).await;
    let sizes: Vec<usize> = gh.calls().iter().map(Vec::len).collect();
    assert_eq!(sizes, vec![MAX_BATCH, MAX_BATCH, 5]);
    assert_eq!(gh.fetched(), (1..=25).collect::<Vec<_>>());
    for n in 1..=25 {
        assert_eq!(st(&t.db, n), "MERGED", "batch-mate {n} stored");
    }
    for n in 101..=105 {
        assert_eq!(st(&t.db, n), "OPEN", "ignored {n}");
    }
}

#[tokio::test]
async fn s4_62_clause1_repo_ignored_after_sweep_keeps_markers_then_resumes() {
    let t = seed("62c1-later", 2);
    let repo = widgets(&t.db);
    discovery_run(&t.db, RUN, None);
    let gh = CountingGh::with(&[(1, Remote::Open), (2, Remote::Open)]);
    sweep(&gh, &t.db).await;
    assert_eq!(gh.fetched(), vec![1, 2]);
    let before: Vec<_> = [1, 2].map(|n| marker(&t.db, n).unwrap()).to_vec();
    assert!(before.iter().all(|m| m.cursor.as_deref() == Some(RUN)));

    // Ignored after being swept; a newer discovery again misses both.
    set_repo_flag(&t.db, repo, "is_ignored", true);
    discovery_run(&t.db, RUN2, None);
    gh.reset();
    let r = sweep(&gh, &t.db).await;
    assert!(gh.calls().is_empty(), "{:?}", gh.calls());
    assert!(r.batches.is_empty());
    let after: Vec<_> = [1, 2].map(|n| marker(&t.db, n).unwrap()).to_vec();
    assert_eq!(after, before, "markers left as they were, no error");
    assert!(after.iter().all(|m| m.last_error.is_none()));
    assert_codes_only(&t.db);

    // Un-ignored: picked up on the next sweep, against the newer run.
    set_repo_flag(&t.db, repo, "is_ignored", false);
    sweep(&gh, &t.db).await;
    assert_eq!(gh.fetched(), vec![1, 2]);
    for n in [1, 2] {
        assert_eq!(marker(&t.db, n).unwrap().cursor.as_deref(), Some(RUN2));
    }
}

#[tokio::test]
async fn s4_62_clause1_archived_repo_prs_are_not_swept_until_unarchived() {
    // Decision (#62): archived repos are excluded like ignored ones,
    // matching the inbox query.
    let t = seed("62c1-archived", 1);
    add_repo(&t.db, 10, 1, "acme/frozen", false, true);
    add_pr(&t.db, 11, 10);
    discovery_run(&t.db, RUN, None);
    let gh = CountingGh::with(&[
        (1, Remote::Closed(CLOSED_AT)),
        (11, Remote::Closed(CLOSED_AT)),
    ]);
    sweep(&gh, &t.db).await;
    assert_eq!(gh.fetched(), vec![1]);
    assert_eq!(st(&t.db, 11), "OPEN");
    set_repo_flag(&t.db, 10, "is_archived", false);
    gh.reset();
    sweep(&gh, &t.db).await;
    assert_eq!(gh.fetched(), vec![11]);
    assert_eq!(st(&t.db, 11), "CLOSED");
}

#[tokio::test]
async fn s4_62_clause1_empty_sweep_writes_no_run_row() {
    // Nothing discovered, everything present, or only ignored PRs absent:
    // no batch is sent, so the run-level `sweep` row is never written.
    let t = seed("62c1-empty", 3);
    let gh = CountingGh::default();
    sweep(&gh, &t.db).await;
    assert!(
        t.db.sync_state(SWEEP_RUN_SCOPE).unwrap().is_none(),
        "never discovered"
    );
    discovery_run(&t.db, RUN, None);
    present(&t.db, &[1, 2, 3]);
    let r = sweep(&gh, &t.db).await;
    assert!(r.batches.is_empty());
    assert!(
        t.db.sync_state(SWEEP_RUN_SCOPE).unwrap().is_none(),
        "all present"
    );
    add_repo(&t.db, 10, 1, "acme/noisy", true, false);
    add_pr(&t.db, 11, 10);
    sweep(&gh, &t.db).await;
    assert!(gh.calls().is_empty(), "{:?}", gh.calls());
    assert!(
        t.db.sync_state(SWEEP_RUN_SCOPE).unwrap().is_none(),
        "only ignored absent"
    );
}

// --- S4 clause 2 (#62): a test fails when the sweep stops requiring the org's latest discovery to have succeeded (last_error IS NULL) ---

#[tokio::test]
async fn s4_62_clause2_latest_discovery_failed_after_a_success_means_no_sweep() {
    // RUN succeeded (last_success set), then RUN2 failed: the row keeps
    // last_success but its latest run (last_started = RUN2) has an error.
    let t = seed("62c2-failed", 3);
    discovery_run(&t.db, RUN, None);
    discovery_run(&t.db, RUN2, Some("Network"));
    let d = t.db.sync_state(&discovery_scope("acme")).unwrap().unwrap();
    assert_eq!(d.last_started.as_deref(), Some(RUN2));
    assert!(d.last_success.is_some() && d.last_error.is_some());
    let gh = CountingGh::with(&[(1, Remote::Closed(CLOSED_AT))]);

    assert!(
        selected(&t.db).is_empty(),
        "failed latest run selects nothing"
    );
    let r = sweep(&gh, &t.db).await;
    assert!(gh.calls().is_empty(), "{:?}", gh.calls());
    assert!(r.batches.is_empty());
    for n in 1..=3 {
        assert_eq!(st(&t.db, n), "OPEN");
        assert!(marker(&t.db, n).is_none());
    }
    // A later successful run: swept again.
    discovery_run(&t.db, RUN3, None);
    sweep(&gh, &t.db).await;
    assert_eq!(gh.fetched(), vec![1, 2, 3]);
    assert_eq!(st(&t.db, 1), "CLOSED");
}

#[tokio::test]
async fn s4_62_clause2_only_the_failed_orgs_prs_are_held_back() {
    // acme's latest discovery failed; acme-labs' succeeded. Each org's own
    // latest run decides.
    let t = seed("62c2-per-org", 2);
    add_org(&t.db, 2, "acme-labs");
    add_repo(&t.db, 10, 2, "acme-labs/widgets", false, false);
    add_pr(&t.db, 11, 10);
    discovery_run(&t.db, RUN, None);
    discovery_run(&t.db, RUN2, Some("RateLimited"));
    org_run(&t.db, "acme-labs", RUN2, None);
    let gh = CountingGh::with(&[
        (1, Remote::Closed(CLOSED_AT)),
        (11, Remote::Closed(CLOSED_AT)),
    ]);
    sweep(&gh, &t.db).await;
    assert_eq!(gh.fetched(), vec![11]);
    assert_eq!(st(&t.db, 1), "OPEN");
    assert_eq!(st(&t.db, 11), "CLOSED");
}

// --- S4 clause 3 (#62): a test fails when the merged/closed update stops being guarded by state = 'OPEN', using a row changed to CLOSED during the gh call ---

#[tokio::test]
async fn s4_62_clause3_row_closed_during_gh_call_is_not_overwritten_by_merged() {
    let t = seed("62c3-merged", 2);
    discovery_run(&t.db, RUN, None);
    let gh = CountingGh::with(&[
        (1, Remote::Merged(MERGED_AT)),
        (2, Remote::Merged(MERGED_AT)),
    ]);
    race_close(&gh, &t.db, 1, CLOSED_AT);
    sweep(&gh, &t.db).await;
    assert_eq!(
        state(&t.db, 1),
        ("CLOSED".into(), None, Some(CLOSED_AT.into())),
        "the MERGED update skips a row no longer OPEN"
    );
    assert_eq!(
        state(&t.db, 2),
        (
            "MERGED".into(),
            Some(MERGED_AT.into()),
            Some(MERGED_AT.into())
        ),
        "its batch-mate still lands"
    );
}

#[tokio::test]
async fn s4_62_clause3_row_closed_during_gh_call_keeps_its_closed_at() {
    // The sweep's (stale) CLOSED answer carries another closedAt; the row
    // a concurrent writer already closed keeps its own.
    const STALE: &str = "2026-11-18T09:55:00Z";
    let t = seed("62c3-closed", 2);
    discovery_run(&t.db, RUN, None);
    let gh = CountingGh::with(&[(1, Remote::Closed(STALE)), (2, Remote::Closed(STALE))]);
    race_close(&gh, &t.db, 1, CLOSED_AT);
    sweep(&gh, &t.db).await;
    assert_eq!(
        state(&t.db, 1),
        ("CLOSED".into(), None, Some(CLOSED_AT.into())),
        "the CLOSED update skips a row no longer OPEN"
    );
    assert_eq!(state(&t.db, 2), ("CLOSED".into(), None, Some(STALE.into())));
}
