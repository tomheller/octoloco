//! Tests for #61 (S4, S9): the closure sweep is the third phase of the one
//! single-flight sync run. It runs about every ten minutes
//! (`SWEEP_INTERVAL_S`), only after a discovery and detail pass that both
//! succeeded; a sweep failure is stored as an error code only, keeps the
//! discovery and detail data and never fails the run; its progress and
//! result ride the typed `sync://progress` / `sync://done` events.
//!
//! Everything runs on fakes: a seeding `OrgSyncer` that stores PRs the way
//! discovery does (and leaves dropped PRs absent), counting fake
//! `DetailSyncer` / `SweepSyncer` seams, a fake `GhClient` behind the real
//! `GhDetailSyncer` / `GhSweepSyncer` (so the sync lane's real
//! `sync_details` / `sweep_closures` run), and a logging fake `gh` first on
//! PATH behind the real runner. No real gh, no network.

use super::*;
use crate::db::discovery::{DiscoveryBatch, PrRow, RepoRow};
use crate::db::sync_state::is_error_code;
use crate::db::writers::epoch_to_iso;
use crate::gh::closure::closure_query;
use crate::sync::scheduler::{Clock, Refused, Scheduler, SyncRunner, Trigger};
use crate::sync::sweep::{SweepBatch, Swept};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri_specta::Event;
use tokio::sync::Notify;

const SECRET: &str = "ghp_SECRET_TOKEN_in_gh_stderr";
const REPO: &str = "R_kgDOAppSweep";
const UPDATED: &str = "2026-11-01T10:00:00Z";
/// Summary stamp of PRs the current discovery run did not see.
const STALE: &str = "2000-01-01T00:00:00Z";
/// Summary stamp of PRs the current discovery run did see.
const FRESH: &str = "9999-12-31T00:00:00Z";
/// Epoch seconds of 2026-11-18T12:00:00Z.
const T0: i64 = 1_795_521_600;

fn pr_id(n: u64) -> String {
    format!("PR_kwDOAppSweep{n:04}")
}

type Log = Arc<Mutex<Vec<String>>>;

fn push(log: &Log, s: impl Into<String>) {
    log.lock().unwrap().push(s.into());
}

fn logged(log: &Log) -> Vec<String> {
    log.lock().unwrap().clone()
}

struct TempDb {
    db: Arc<Db>,
    dir: PathBuf,
}

impl Drop for TempDb {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn temp_db(tag: &str) -> TempDb {
    let dir = std::env::temp_dir().join(format!("octoloco-s61-{tag}-{}", std::process::id()));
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
    TempDb {
        db: Arc::new(db),
        dir,
    }
}

// ---- fakes ------------------------------------------------------------

/// Discovery fake: stores the PRs in `present` the way discovery does and
/// stamps them as seen by this run; every other stored PR is stamped as
/// unseen (absent), so the sweep selects it. `fail` makes it fail with a
/// rate-limit error instead.
struct SeedingSyncer {
    present: Mutex<Vec<u64>>,
    fail: Mutex<Option<GhError>>,
    calls: AtomicUsize,
    log: Log,
}

impl SeedingSyncer {
    fn new(present: &[u64], log: &Log) -> Self {
        Self {
            present: Mutex::new(present.to_vec()),
            fail: Mutex::new(None),
            calls: AtomicUsize::new(0),
            log: Arc::clone(log),
        }
    }
    fn set_present(&self, p: &[u64]) {
        *self.present.lock().unwrap() = p.to_vec();
    }
    fn set_fail(&self, e: Option<GhError>) {
        *self.fail.lock().unwrap() = e;
    }
}

fn pr_row(n: u64) -> PrRow {
    PrRow {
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
        head_sha: None,
        base_ref: None,
        review_decision: None,
        mergeable: None,
        merge_state_status: None,
        ci_state: None,
        additions: None,
        deletions: None,
        changed_files: None,
        created_at: "2026-10-01T00:00:00Z".into(),
        remote_updated_at: UPDATED.into(),
        closed_at: None,
        merged_at: None,
        participants: vec![],
        labels: vec![],
    }
}

impl OrgSyncer for SeedingSyncer {
    async fn sync_org(&self, db: &Db, org: &EnabledOrg) -> Result<usize, OrgSyncError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        push(&self.log, format!("discovery:{}", org.login));
        if let Some(e) = self.fail.lock().unwrap().clone() {
            return Err(OrgSyncError::Gh(e));
        }
        let present = self.present.lock().unwrap().clone();
        let batch = DiscoveryBatch {
            repos: vec![RepoRow {
                node_id: REPO.into(),
                name: "widgets".into(),
                full_name: "acme/widgets".into(),
                default_branch: None,
                is_archived: false,
            }],
            prs: present.iter().map(|n| pr_row(*n)).collect(),
        };
        db.upsert_discovery(org.id, &batch)
            .map_err(OrgSyncError::Db)?;
        // Discovery stamps the PRs it saw with the wall clock; restamp so
        // "seen by this run" / "absent from it" do not depend on it.
        db.write(|c| {
            c.execute("UPDATE pull_request SET summary_fetched_at = ?1", [STALE])?;
            for n in &present {
                c.execute(
                    "UPDATE pull_request SET summary_fetched_at = ?1 WHERE node_id = ?2",
                    [FRESH, &pr_id(*n)],
                )?;
            }
            Ok(())
        })
        .map_err(OrgSyncError::Db)?;
        Ok(present.len())
    }
}

/// Detail fake: no batches, logs its call; optionally fails its selection.
#[derive(Default)]
struct FakeDetail {
    fail: bool,
    calls: AtomicUsize,
    log: Option<Log>,
}

impl DetailSyncer for FakeDetail {
    async fn sync_details(&self, _db: &Db, _now: &str) -> Result<DetailRun, DbError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if let Some(l) = &self.log {
            push(l, "detail");
        }
        if self.fail {
            return Err(DbError::InvalidOrgLogin(SECRET.into()));
        }
        Ok(DetailRun::default())
    }
}

/// What the counting sweep fake answers.
#[derive(Clone, Copy)]
enum SweepAnswer {
    /// One batch: one merged, one still open.
    Ok,
    /// No batch (nothing absent).
    Empty,
    /// The selection read fails (free text that must not be stored).
    DbErr,
    /// Panics inside the sweep.
    Panic,
}

/// Counting `SweepSyncer` fake: logs each call, records the `now` it got,
/// optionally parks its first call on a gate (signals `entered`, waits for
/// `release`); later calls pass straight through.
struct FakeSweep {
    answer: Mutex<SweepAnswer>,
    calls: AtomicUsize,
    in_flight: AtomicUsize,
    max_in_flight: AtomicUsize,
    nows: Mutex<Vec<String>>,
    gate: Mutex<Option<(Arc<Notify>, Arc<Notify>)>>,
    log: Option<Log>,
}

impl FakeSweep {
    fn new(answer: SweepAnswer) -> Self {
        Self {
            answer: Mutex::new(answer),
            calls: AtomicUsize::new(0),
            in_flight: AtomicUsize::new(0),
            max_in_flight: AtomicUsize::new(0),
            nows: Mutex::new(Vec::new()),
            gate: Mutex::new(None),
            log: None,
        }
    }
    fn logged(answer: SweepAnswer, log: &Log) -> Self {
        Self {
            log: Some(Arc::clone(log)),
            ..Self::new(answer)
        }
    }
    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl SweepSyncer for FakeSweep {
    async fn sweep(&self, _db: &Db, now: &str) -> Result<SweepRun, DbError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let n = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_in_flight.fetch_max(n, Ordering::SeqCst);
        self.nows.lock().unwrap().push(now.to_string());
        if let Some(l) = &self.log {
            push(l, "sweep");
        }
        let gate = self.gate.lock().unwrap().take();
        if let Some((entered, release)) = gate {
            entered.notify_one();
            release.notified().await;
        }
        self.in_flight.fetch_sub(1, Ordering::SeqCst);
        let answer = *self.answer.lock().unwrap();
        match answer {
            SweepAnswer::Ok => Ok(SweepRun {
                batches: vec![SweepBatch {
                    ids: vec![pr_id(1), pr_id(2)],
                    result: Ok(Swept {
                        merged: 1,
                        still_open: 1,
                        ..Swept::default()
                    }),
                }],
                skipped: vec![],
            }),
            SweepAnswer::Empty => Ok(SweepRun::default()),
            SweepAnswer::DbErr => Err(DbError::InvalidOrgLogin(SECRET.into())),
            SweepAnswer::Panic => panic!("sweep blew up: {SECRET}"),
        }
    }
}

/// Fake `GhClient` behind the real `GhDetailSyncer` and `GhSweepSyncer`:
/// `graphql` answers the batched detail query, `graphql_partial` answers
/// the by-id closure query from `remote` (absent -> still OPEN), or fails
/// with secret-bearing text when `fail_sweep`. Logs which query it got.
#[derive(Default)]
struct FakeGh {
    remote: HashMap<String, &'static str>,
    fail_sweep: bool,
    detail_calls: AtomicUsize,
    sweep_calls: AtomicUsize,
    log: Option<Log>,
}

fn detail_node(id: &str) -> Value {
    json!({
        "id": id,
        "number": id[id.len() - 4..].parse::<u64>().unwrap(),
        "updatedAt": UPDATED,
        "headRefOid": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "reviews": {"nodes": []},
        "reviewThreads": {"nodes": []},
        "files": {"totalCount": 0, "nodes": []},
        "comments": {"nodes": [{
            "id": format!("IC_{id}"),
            "bodyText": "looks good",
            "url": format!("https://github.com/acme/widgets/pull/1#c-{id}"),
            "createdAt": UPDATED,
            "author": {"__typename": "User", "login": "bob"},
        }]},
        "commits": {"nodes": []},
        "timelineItems": {"nodes": []},
    })
}

fn closure_body(ids: &[&str], remote: &HashMap<String, &'static str>) -> Value {
    let data: serde_json::Map<String, Value> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| {
            let state = remote.get(*id).copied().unwrap_or("OPEN");
            let at = (state != "OPEN").then_some("2026-11-18T09:30:00Z");
            (
                crate::gh::closure::alias(i),
                json!({"__typename": "PullRequest", "id": id, "state": state,
                    "merged": state == "MERGED",
                    "mergedAt": if state == "MERGED" { at } else { None },
                    "closedAt": at}),
            )
        })
        .collect();
    json!({ "data": data })
}

fn var_ids<'a>(vars: &'a [(&'a str, &'a str)]) -> Vec<&'a str> {
    (0..vars.len())
        .map(|i| {
            let key = format!("id{i}");
            vars.iter().find(|(k, _)| *k == key).unwrap().1
        })
        .collect()
}

impl GhClient for FakeGh {
    async fn auth_status(&self) -> Result<String, GhError> {
        Err(GhError::Forbidden("unused".into()))
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        Err(GhError::Forbidden("unused".into()))
    }
    async fn graphql(&self, query: &str, vars: &[(&str, &str)]) -> Result<Value, GhError> {
        assert_eq!(query, crate::gh::detail::batch_query(vars.len()).unwrap());
        self.detail_calls.fetch_add(1, Ordering::SeqCst);
        if let Some(l) = &self.log {
            push(l, "gh:detail");
        }
        let data: serde_json::Map<String, Value> = var_ids(vars)
            .into_iter()
            .enumerate()
            .map(|(i, id)| (crate::gh::detail::alias(i), detail_node(id)))
            .collect();
        Ok(json!({ "data": data }))
    }
    async fn graphql_partial(&self, query: &str, vars: &[(&str, &str)]) -> Result<Value, GhError> {
        // Only the read-only by-id closure query reaches it.
        assert_eq!(query, closure_query(vars.len()).unwrap());
        self.sweep_calls.fetch_add(1, Ordering::SeqCst);
        if let Some(l) = &self.log {
            push(l, "gh:closure");
        }
        if self.fail_sweep {
            return Err(GhError::Network(SECRET.into()));
        }
        Ok(closure_body(&var_ids(vars), &self.remote))
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        Err(GhError::Forbidden("unused".into()))
    }
    async fn my_teams(&self, _page: u32) -> Result<Value, GhError> {
        Err(GhError::Forbidden("unused".into()))
    }
}

/// Records every event (name, JSON payload) and logs its name, phase
/// included for progress.
struct Recorder {
    seen: Mutex<Vec<(String, Value)>>,
    log: Log,
}

impl Recorder {
    fn new(log: &Log) -> Self {
        Self {
            seen: Mutex::new(Vec::new()),
            log: Arc::clone(log),
        }
    }
    fn payloads(&self) -> Vec<(String, Value)> {
        self.seen.lock().unwrap().clone()
    }
    fn progress(&self, phase: &str) -> Vec<Value> {
        self.payloads()
            .into_iter()
            .filter(|(n, p)| n == "sync://progress" && p["phase"] == json!(phase))
            .map(|(_, p)| p)
            .collect()
    }
}

impl EventSink for Recorder {
    fn emit<E: Event + Serialize + Clone>(&self, event: &E) {
        let v = serde_json::to_value(event).unwrap();
        let label = match v.get("phase").and_then(Value::as_str) {
            Some(p) => format!("{}:{p}", E::NAME),
            None => E::NAME.to_string(),
        };
        push(&self.log, label);
        self.seen.lock().unwrap().push((E::NAME.to_string(), v));
    }
}

/// A settable ISO clock that advances one second per reading.
#[derive(Clone)]
struct IsoClock(Arc<AtomicI64>);

impl IsoClock {
    fn at(secs: i64) -> Self {
        Self(Arc::new(AtomicI64::new(secs)))
    }
    fn set(&self, secs: i64) {
        self.0.store(secs, Ordering::SeqCst);
    }
    fn now_fn(&self) -> impl Fn() -> String + Send + Sync + 'static {
        let c = Arc::clone(&self.0);
        move || epoch_to_iso(c.fetch_add(1, Ordering::SeqCst))
    }
}

fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(f)
}

fn state(db: &Db, scope: &str) -> SyncStateRow {
    read_sync_state(db, scope)
        .unwrap()
        .unwrap_or_else(|| panic!("no sync_state row for {scope}"))
}

fn pr_state(db: &Db, n: u64) -> String {
    db.read(|c| {
        Ok(c.query_row(
            "SELECT state FROM pull_request WHERE node_id = ?1",
            [pr_id(n)],
            |r| r.get(0),
        )?)
    })
    .unwrap()
}

fn stored_prs(db: &Db) -> i64 {
    db.read(|c| Ok(c.query_row("SELECT COUNT(*) FROM pull_request", [], |r| r.get(0))?))
        .unwrap()
}

fn has_detail(db: &Db, n: u64) -> bool {
    db.read(|c| crate::db::detail::load_detail(c, &pr_id(n)))
        .unwrap()
        .is_some_and(|d| !d.comments.is_empty())
}

fn all_sync_state_text(db: &Db) -> String {
    let rows: Vec<String> = db
        .read(|c| {
            let mut s = c.prepare(
                "SELECT scope || '|' || COALESCE(last_started,'') || '|' ||
                        COALESCE(last_success,'') || '|' || COALESCE(last_error,'') || '|' ||
                        COALESCE(cursor,'') || '|' || COALESCE(etag,'')
                 FROM sync_state ORDER BY scope",
            )?;
            let r = s.query_map([], |r| r.get(0))?;
            Ok(r.collect::<Result<Vec<_>, _>>()?)
        })
        .unwrap();
    rows.join("\n")
}

fn sweep_run_rows(db: &Db) -> i64 {
    db.read(|c| {
        Ok(c.query_row(
            "SELECT COUNT(*) FROM sync_state WHERE scope = 'sweep'",
            [],
            |r| r.get(0),
        )?)
    })
    .unwrap()
}

fn store_sweep_row(db: &Db, started: i64) {
    record_sync_state(
        db,
        SWEEP_RUN_SCOPE,
        &epoch_to_iso(started),
        &epoch_to_iso(started),
        None,
    )
    .unwrap();
}

// --- S4 clause 1 (#61): the closure sweep runs about every ten minutes after a successful discovery and detail pass, inside the same single-flight run, never as a second concurrent sync ---

#[test]
fn s4_c1_sweep_due_is_ten_minutes_since_the_last_sweep_start() {
    assert_eq!(SWEEP_INTERVAL_S, 600);
    let last = epoch_to_iso(T0);
    assert!(sweep_due(None, &epoch_to_iso(T0)), "never swept: due");
    assert!(!sweep_due(Some(&last), &epoch_to_iso(T0)));
    assert!(!sweep_due(Some(&last), &epoch_to_iso(T0 + 599)));
    assert!(sweep_due(Some(&last), &epoch_to_iso(T0 + 600)));
    assert!(sweep_due(Some(&last), &epoch_to_iso(T0 + 3600)));
    assert!(
        sweep_due(Some(&last), &epoch_to_iso(T0 - 1)),
        "clock went back: due"
    );
    assert!(
        sweep_due(Some("garbage"), &epoch_to_iso(T0)),
        "unreadable last: as none"
    );
    assert!(!sweep_due(None, "not a time"), "broken clock: never due");
    for s in [T0, 0, 951_782_400, 4_102_444_799] {
        assert_eq!(iso_to_epoch(&epoch_to_iso(s)), Some(s), "round trip {s}");
    }
    assert_eq!(iso_to_epoch("2026-11-18T12:00:00+01:00"), None);
    assert_eq!(iso_to_epoch("2026-13-18T12:00:00Z"), None);
}

#[test]
fn s4_c1_sweep_runs_after_discovery_and_detail_in_the_same_run() {
    let t = temp_db("c1-order");
    let log: Log = Arc::default();
    let org = SeedingSyncer::new(&[1, 2, 3], &log);
    let gh = FakeGh {
        remote: [(pr_id(3), "MERGED")].into_iter().collect(),
        log: Some(Arc::clone(&log)),
        ..FakeGh::default()
    };
    let detail = GhDetailSyncer(FakeGh {
        log: Some(Arc::clone(&log)),
        ..FakeGh::default()
    });
    let sweep = SweepPhase::new(GhSweepSyncer(gh));
    let clock = IsoClock::at(T0);
    // First run: PRs 1-3 discovered, detail stored, nothing absent yet.
    block_on(run_sync_sweeping_with(
        &t.db,
        &org,
        &detail,
        &sweep,
        &Recorder::new(&Log::default()),
        clock.now_fn(),
    ));
    assert_eq!(
        sweep.syncer.0.sweep_calls.load(Ordering::SeqCst),
        0,
        "nothing absent"
    );
    log.lock().unwrap().clear();

    // Ten minutes later PR 3 is gone from discovery: the sweep finds it merged.
    clock.set(T0 + 700);
    org.set_present(&[1, 2]);
    let rec = Recorder::new(&log);
    let done = block_on(run_sync_sweeping_with(
        &t.db,
        &org,
        &detail,
        &sweep,
        &rec,
        clock.now_fn(),
    ));
    assert_eq!(
        logged(&log),
        [
            "discovery:acme",
            "sync://progress:Discovery",
            "gh:closure",
            "sync://progress:Sweep",
            "sync://done",
        ],
        "discovery, (no changed detail), then the sweep's one closure query, its progress, then one done"
    );
    assert_eq!(pr_state(&t.db, 3), "MERGED", "the sweep's state landed");
    assert_eq!(
        rec.progress("Sweep"),
        [
            json!({"phase": "Sweep", "org": "", "done": 1, "total": 1, "prs": 1, "failed": 0, "error": null})
        ]
    );
    assert!(done.ok);
    assert!(done.sweep_ran);
    assert_eq!(
        (done.sweep_closed, done.sweep_unverifiable, done.sweep_error),
        (1, 0, None)
    );
    let s = state(&t.db, SWEEP_RUN_SCOPE);
    assert_eq!(s.last_error, None);
    assert!(s.last_success.is_some());
    assert_eq!(sweep.syncer.0.sweep_calls.load(Ordering::SeqCst), 1);
}

#[test]
fn s4_c1_event_order_is_discovery_detail_sweep_then_one_done() {
    let t = temp_db("c1-events");
    let log: Log = Arc::default();
    let org = SeedingSyncer::new(&[1, 2], &log);
    // Real detail over the fake gh: two changed PRs, one detail batch.
    let detail = GhDetailSyncer(FakeGh {
        log: Some(Arc::clone(&log)),
        ..FakeGh::default()
    });
    let sweep = SweepPhase::new(FakeSweep::logged(SweepAnswer::Ok, &log));
    let rec = Recorder::new(&log);
    let done = block_on(run_sync_sweeping_with(
        &t.db,
        &org,
        &detail,
        &sweep,
        &rec,
        IsoClock::at(T0).now_fn(),
    ));
    assert_eq!(
        logged(&log),
        [
            "discovery:acme",
            "sync://progress:Discovery",
            "gh:detail",
            "sync://progress:Detail",
            "sweep",
            "sync://progress:Sweep",
            "sync://done",
        ]
    );
    assert!(done.ok && done.sweep_ran);
    assert_eq!((done.detail_prs, done.sweep_closed), (2, 1));
}

#[test]
fn s4_c1_not_due_means_zero_sweep_calls_and_due_again_after_ten_minutes() {
    let t = temp_db("c1-due");
    let log: Log = Arc::default();
    let org = SeedingSyncer::new(&[1], &log);
    let detail = FakeDetail::default();
    // Empty answer: the real sweep would store no `sweep` row, so only the
    // in-memory stamp holds the next sweep back.
    let sweep = SweepPhase::new(FakeSweep::new(SweepAnswer::Empty));
    let clock = IsoClock::at(T0);
    let run = |sink: &Recorder| {
        block_on(run_sync_sweeping_with(
            &t.db,
            &org,
            &detail,
            &sweep,
            sink,
            clock.now_fn(),
        ))
    };
    let first = run(&Recorder::new(&log));
    assert!(first.sweep_ran);
    assert_eq!(sweep.syncer.calls(), 1);
    let stamp = iso_to_epoch(&sweep.last_started().unwrap()).unwrap();
    assert_eq!(sweep.syncer.nows.lock().unwrap()[0], epoch_to_iso(stamp));

    // Every later cycle inside ten minutes: discovery and detail run, the
    // sweep is not called at all.
    for secs in [10, 120, 300, 590] {
        clock.set(stamp + secs);
        let done = run(&Recorder::new(&log));
        assert!(done.ok);
        assert!(!done.sweep_ran, "+{secs}s: not due");
    }
    assert_eq!(sweep.syncer.calls(), 1, "not due: zero sweep calls");
    assert_eq!(org.calls.load(Ordering::SeqCst), 5, "discovery every cycle");
    assert_eq!(detail.calls.load(Ordering::SeqCst), 5, "detail every cycle");

    clock.set(stamp + 600);
    let due = run(&Recorder::new(&log));
    assert!(due.sweep_ran, "ten minutes later: due");
    assert_eq!(sweep.syncer.calls(), 2);
}

#[test]
fn s4_c1_restart_reads_the_stored_sweep_row() {
    let t = temp_db("c1-restart");
    let log: Log = Arc::default();
    let org = SeedingSyncer::new(&[1], &log);
    let detail = FakeDetail::default();
    // A sweep that sent a batch stored `sweep` five minutes before "now".
    store_sweep_row(&t.db, T0 - 300);

    // A fresh process (empty in-memory stamp) honours the stored row.
    let fresh = SweepPhase::new(FakeSweep::new(SweepAnswer::Empty));
    assert_eq!(fresh.last_started(), None);
    let done = block_on(run_sync_sweeping_with(
        &t.db,
        &org,
        &detail,
        &fresh,
        &Recorder::new(&log),
        IsoClock::at(T0).now_fn(),
    ));
    assert!(!done.sweep_ran);
    assert_eq!(
        fresh.syncer.calls(),
        0,
        "restart within ten minutes: no sweep"
    );

    // Ten minutes after the stored sweep: due.
    let done = block_on(run_sync_sweeping_with(
        &t.db,
        &org,
        &detail,
        &fresh,
        &Recorder::new(&log),
        IsoClock::at(T0 + 300).now_fn(),
    ));
    assert!(done.sweep_ran);
    assert_eq!(fresh.syncer.calls(), 1);

    // No stored row at all: the first successful run after a restart sweeps.
    let t2 = temp_db("c1-restart-none");
    let other = SweepPhase::new(FakeSweep::new(SweepAnswer::Empty));
    let done = block_on(run_sync_sweeping_with(
        &t2.db,
        &org,
        &detail,
        &other,
        &Recorder::new(&log),
        IsoClock::at(T0).now_fn(),
    ));
    assert!(done.sweep_ran);

    // The later of stored and in-memory wins either way.
    store_sweep_row(&t2.db, T0 - 3600);
    assert!(
        !other.is_due(&t2.db, &epoch_to_iso(T0 + 60)),
        "memory is newer"
    );
    store_sweep_row(&t2.db, T0 + 500);
    assert!(
        !other.is_due(&t2.db, &epoch_to_iso(T0 + 700)),
        "stored is newer"
    );
    assert!(other.is_due(&t2.db, &epoch_to_iso(T0 + 1100)));
}

#[test]
fn s4_c1_sweep_is_skipped_when_discovery_or_detail_failed_or_rate_limited() {
    let log: Log = Arc::default();
    let cases: [(&str, Option<GhError>, bool); 3] = [
        ("rate", Some(GhError::RateLimited { reset: 0 }), false),
        ("disc", Some(GhError::Network(SECRET.into())), false),
        ("detail", None, true),
    ];
    for (tag, disc_err, detail_fails) in cases {
        let t = temp_db(&format!("c1-skip-{tag}"));
        let org = SeedingSyncer::new(&[1], &log);
        org.set_fail(disc_err);
        let detail = FakeDetail {
            fail: detail_fails,
            ..FakeDetail::default()
        };
        let sweep = SweepPhase::new(FakeSweep::new(SweepAnswer::Ok));
        let rec = Recorder::new(&log);
        let done = block_on(run_sync_sweeping_with(
            &t.db,
            &org,
            &detail,
            &sweep,
            &rec,
            IsoClock::at(T0).now_fn(),
        ));
        assert!(!done.ok, "{tag}: the run itself failed");
        assert!(!done.sweep_ran, "{tag}: no sweep after a failed pass");
        assert_eq!(sweep.syncer.calls(), 0, "{tag}");
        assert!(rec.progress("Sweep").is_empty(), "{tag}");
        assert_eq!(sweep.last_started(), None, "{tag}: a skip is not a sweep");
        assert!(read_sync_state(&t.db, SWEEP_RUN_SCOPE).unwrap().is_none());

        // The next successful run sweeps (the skip did not use the slot).
        org.set_fail(None);
        let ok_detail = FakeDetail::default();
        let done = block_on(run_sync_sweeping_with(
            &t.db,
            &org,
            &ok_detail,
            &sweep,
            &Recorder::new(&log),
            IsoClock::at(T0 + 5).now_fn(),
        ));
        assert!(done.ok && done.sweep_ran, "{tag}: recovered run sweeps");
        assert_eq!(sweep.syncer.calls(), 1, "{tag}");
    }
}

#[test]
fn s4_c1_discovery_only_runs_never_sweep() {
    // `run_sync_with` (discovery and detail only) has no sweep phase.
    let t = temp_db("c1-nosweep");
    let log: Log = Arc::default();
    let org = SeedingSyncer::new(&[1], &log);
    let rec = Recorder::new(&log);
    let done = block_on(run_sync_with(
        &t.db,
        &org,
        &FakeDetail::default(),
        &rec,
        IsoClock::at(T0).now_fn(),
    ));
    assert!(done.ok && !done.sweep_ran);
    assert!(rec.progress("Sweep").is_empty());
}

struct ZeroClock;

impl Clock for ZeroClock {
    fn now(&self) -> Duration {
        Duration::ZERO
    }
}

/// What the fake app runner uses; the test keeps a handle to inspect it.
struct Parts {
    db: Arc<Db>,
    org: SeedingSyncer,
    detail: FakeDetail,
    sweep: SweepPhase<FakeSweep>,
    sink: Recorder,
    clock: IsoClock,
    runs: AtomicUsize,
}

/// The scheduler body under test: exactly what `AppSyncRunner::run` does
/// (one `run_sync` call: discovery, detail, sweep when due), with fakes in
/// place of gh and Tauri.
struct FakeAppRunner(Arc<Parts>);

impl SyncRunner for FakeAppRunner {
    type Error = std::convert::Infallible;
    async fn run(&self) -> Result<(), Self::Error> {
        let p = &self.0;
        p.runs.fetch_add(1, Ordering::SeqCst);
        run_sync_sweeping_with(
            &p.db,
            &p.org,
            &p.detail,
            &p.sweep,
            &p.sink,
            p.clock.now_fn(),
        )
        .await;
        Ok(())
    }
}

fn parts(t: &TempDb, log: &Log, sweep: FakeSweep) -> Arc<Parts> {
    Arc::new(Parts {
        db: Arc::clone(&t.db),
        org: SeedingSyncer::new(&[1, 2], log),
        detail: FakeDetail {
            log: Some(Arc::clone(log)),
            ..FakeDetail::default()
        },
        sweep: SweepPhase::new(sweep),
        sink: Recorder::new(log),
        clock: IsoClock::at(T0),
        runs: AtomicUsize::new(0),
    })
}

#[test]
fn s4_c1_single_flight_is_held_across_a_held_open_sweep_and_300_triggers_start_nothing() {
    let t = temp_db("c1-flight");
    let log: Log = Arc::default();
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let fake = FakeSweep::logged(SweepAnswer::Ok, &log);
    *fake.gate.lock().unwrap() = Some((Arc::clone(&entered), Arc::clone(&release)));
    let r = parts(&t, &log, fake);
    let sched = Arc::new(Scheduler::new(
        ZeroClock,
        FakeAppRunner(Arc::clone(&r)),
        Duration::from_secs(60),
    ));

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .build()
        .unwrap();
    let (first, refusals, running) = rt.block_on(async {
        let s1 = Arc::clone(&sched);
        let first = tokio::spawn(async move { s1.trigger(Trigger::Manual).await.is_ok() });
        // The sweep call is in flight (discovery and detail already done).
        entered.notified().await;
        let running = sched.is_running();
        let mut handles = Vec::new();
        for i in 0..300 {
            let s = Arc::clone(&sched);
            let trig = [Trigger::Manual, Trigger::Focus, Trigger::Interval][i % 3];
            handles.push(tokio::spawn(async move { s.trigger(trig).await.err() }));
        }
        let mut refusals = Vec::new();
        for h in handles {
            refusals.push(h.await.unwrap());
        }
        release.notify_one();
        (first.await.unwrap(), refusals, running)
    });

    assert!(first, "the held run finished");
    assert!(running, "the scheduler run is in flight during the sweep");
    assert_eq!(refusals.len(), 300);
    assert!(
        refusals.iter().all(|r| *r == Some(Refused::AlreadyRunning)),
        "{refusals:?}"
    );
    assert!(!sched.is_running(), "released once the sweep finished");
    assert_eq!(r.runs.load(Ordering::SeqCst), 1, "one scheduler run");
    assert_eq!(r.org.calls.load(Ordering::SeqCst), 1, "one discovery");
    assert_eq!(r.detail.calls.load(Ordering::SeqCst), 1, "one detail pass");
    assert_eq!(r.sweep.syncer.calls(), 1, "one sweep");
    assert_eq!(r.sweep.syncer.max_in_flight.load(Ordering::SeqCst), 1);
    let events: Vec<String> = logged(&log)
        .into_iter()
        .filter(|e| !e.starts_with("discovery:"))
        .collect();
    assert_eq!(
        events,
        [
            "sync://progress:Discovery",
            "detail",
            "sweep",
            "sync://progress:Sweep",
            "sync://done",
        ],
        "three phases inside one run with exactly one done"
    );

    // Released: the next trigger starts a run (sweep not due yet).
    assert!(rt.block_on(sched.trigger(Trigger::Manual)).is_ok());
    assert_eq!(r.runs.load(Ordering::SeqCst), 2);
    assert_eq!(r.sweep.syncer.calls(), 1);
}

#[test]
fn s4_c1_flag_is_released_after_a_panic_in_the_sweep_phase() {
    let t = temp_db("c1-panic");
    let log: Log = Arc::default();
    let r = parts(&t, &log, FakeSweep::new(SweepAnswer::Panic));
    let sched = Arc::new(Scheduler::new(
        ZeroClock,
        FakeAppRunner(Arc::clone(&r)),
        Duration::from_secs(60),
    ));
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .build()
        .unwrap();
    let s1 = Arc::clone(&sched);
    let j = rt.block_on(rt.spawn(async move { s1.trigger(Trigger::Manual).await }));
    // #76 changed this expectation: the sweep's panic is caught inside the
    // run, so the run (and the task) finishes normally instead of panicking.
    assert!(
        j.unwrap().is_ok(),
        "the sweep's panic is caught inside the run"
    );
    assert_eq!(r.sweep.syncer.calls(), 1);
    assert!(
        !sched.is_running(),
        "the guard was released after the panic"
    );

    // The next trigger runs. #76 changed this expectation too: the panicked
    // sweep's stamp was reset, so the sweep is due again and runs.
    *r.sweep.syncer.answer.lock().unwrap() = SweepAnswer::Ok;
    assert!(rt.block_on(sched.trigger(Trigger::Focus)).is_ok());
    assert_eq!(r.runs.load(Ordering::SeqCst), 2);
    assert_eq!(r.sweep.syncer.calls(), 2, "swept again after the panic");
    assert!(!sched.is_running());
}

// ---- fake `gh` on PATH behind the real runner -------------------------

/// A fake `gh` first on an injected PATH: appends each argv (one arg per
/// line, then `--END--`) to `calls.log` and prints `out.json`. The child
/// gets a fake token and a dead proxy, never NO_PROXY.
struct PathGh {
    dir: PathBuf,
}

impl PathGh {
    fn new(tag: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("octoloco-s61-gh-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = format!(
            "#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\" >> '{d}/calls.log'; done\n\
             printf '%s\\n' --END-- >> '{d}/calls.log'\n\
             printf '%s\\n' \"${{NO_PROXY-<unset>}}\" \"${{HTTPS_PROXY-<unset>}}\" \
             \"${{GH_TOKEN-<unset>}}\" > '{d}/env.log'\n\
             cat '{d}/out.json'\n",
            d = dir.display()
        );
        let gh = dir.join("gh");
        std::fs::write(&gh, script).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        PathGh { dir }
    }
    fn answer(&self, body: &Value) {
        std::fs::write(self.dir.join("out.json"), body.to_string()).unwrap();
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
    fn calls(&self) -> Vec<Vec<String>> {
        let log = self.dir.join("calls.log");
        if !log.exists() {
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

/// The real `graphql_partial` runner path with only the environment
/// injected, so `gh` resolves to the fake. Nothing else is reachable.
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
        crate::gh::client::real_graphql_partial(q, vars, self.env.clone()).await
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        unreachable!("the sweep only uses graphql_partial")
    }
    async fn my_teams(&self, _page: u32) -> Result<Value, GhError> {
        unreachable!("the sweep only uses graphql_partial")
    }
}

/// The read-only by-id closure query through `gh api graphql`, nothing else.
fn assert_closure_query_only(argv: &[String]) {
    assert_eq!(&argv[..4], ["api", "--hostname", "github.com", "graphql"]);
    assert!(argv.iter().all(|a| !a.contains("mutation")), "{argv:?}");
    assert!(
        argv.iter().all(|a| !a.contains("timelineItems")),
        "{argv:?}"
    );
    assert!(argv.iter().all(|a| !a.contains("search")), "{argv:?}");
    assert!(
        argv.iter()
            .any(|a| a.contains("... on PullRequest { state merged mergedAt closedAt }")),
        "{argv:?}"
    );
    assert!(argv.iter().all(|a| !a.contains("fake-token")), "{argv:?}");
}

#[test]
fn s4_c1_fake_gh_on_path_sees_only_the_closure_query_and_no_call_when_not_due() {
    let t = temp_db("c1-path");
    let log: Log = Arc::default();
    let org = SeedingSyncer::new(&[1, 2, 3], &log);
    let fake = PathGh::new("c1");
    let sweep = SweepPhase::new(GhSweepSyncer(PathClient { env: fake.env() }));
    let clock = IsoClock::at(T0);
    let run = || {
        block_on(run_sync_sweeping_with(
            &t.db,
            &org,
            &NoDetail,
            &sweep,
            &Recorder::new(&log),
            clock.now_fn(),
        ))
    };
    // First run: nothing absent, so the due sweep sends nothing.
    let done = run();
    assert!(done.sweep_ran);
    assert!(fake.calls().is_empty(), "nothing absent: no gh call");

    // PR 3 drops out; within ten minutes nothing is due: no gh call.
    org.set_present(&[1, 2]);
    clock.set(T0 + 120);
    fake.answer(&closure_body(&[pr_id(3).as_str()], &HashMap::new()));
    let done = run();
    assert!(done.ok && !done.sweep_ran);
    assert!(
        fake.calls().is_empty(),
        "not due: the fake gh never started"
    );

    // Due: exactly one gh call, the read-only by-id closure query.
    clock.set(T0 + 700);
    let done = run();
    assert!(done.ok && done.sweep_ran, "{done:?}");
    assert_eq!(done.sweep_error, None);
    let calls = fake.calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_closure_query_only(&calls[0]);
    assert!(calls[0].contains(&format!("id0={}", pr_id(3))), "{calls:?}");
    let env = fake.child_env();
    assert_eq!(env[0], "<unset>", "NO_PROXY never set");
    assert_eq!(env[1], "http://127.0.0.1:9");
    assert_eq!(env[2], "fake-token-not-real");

    // PR 4 drops out right after: not due again, still one call.
    clock.set(T0 + 760);
    let done = run();
    assert!(!done.sweep_ran);
    assert_eq!(fake.calls().len(), 1, "{:?}", fake.calls());
}

// --- S4 clause 2 (#61): a sweep failure is recorded in sync_state as an error code only and keeps discovery and detail data ---

#[test]
fn s4_c2_sweep_failure_records_code_only_keeps_data_and_does_not_fail_the_run() {
    let t = temp_db("c2-fail");
    let log: Log = Arc::default();
    let org = SeedingSyncer::new(&[1, 2, 3], &log);
    let detail = GhDetailSyncer(FakeGh::default());
    let sweep = SweepPhase::new(GhSweepSyncer(FakeGh {
        fail_sweep: true,
        ..FakeGh::default()
    }));
    let clock = IsoClock::at(T0);
    // First run stores discovery and detail for PRs 1-3 (and sweeps nothing).
    block_on(run_sync_sweeping_with(
        &t.db,
        &org,
        &detail,
        &sweep,
        &Recorder::new(&log),
        clock.now_fn(),
    ));
    assert!((1..=3).all(|n| has_detail(&t.db, n)));

    // PR 3 drops out; the due sweep's gh call fails with secret text.
    org.set_present(&[1, 2]);
    clock.set(T0 + 700);
    let rec = Recorder::new(&log);
    let done = block_on(run_sync_sweeping_with(
        &t.db,
        &org,
        &detail,
        &sweep,
        &rec,
        clock.now_fn(),
    ));
    assert_eq!(sweep.syncer.0.sweep_calls.load(Ordering::SeqCst), 1);

    // The run is still ok: discovery and detail succeeded.
    assert!(done.ok, "a sweep failure does not fail the run");
    assert_eq!(done.error, None);
    assert_eq!(done.detail_error, None);
    assert!(done.sweep_ran);
    assert_eq!(done.sweep_error, Some(SyncErrorCode::Network));
    assert_eq!(
        state(&t.db, RUN_SCOPE).last_error,
        None,
        "the run row is ok"
    );
    assert_eq!(state(&t.db, &org_scope("acme")).last_error, None);
    assert_eq!(state(&t.db, DETAIL_SCOPE).last_error, None);

    // Discovery and detail data are kept; the absent PR stays OPEN.
    assert_eq!(stored_prs(&t.db), 3);
    assert!((1..=3).all(|n| has_detail(&t.db, n)), "detail rows kept");
    assert_eq!(pr_state(&t.db, 3), "OPEN");

    // Exactly one `sweep` row, written once (by sweep_closures), code only.
    assert_eq!(sweep_run_rows(&t.db), 1);
    let s = state(&t.db, SWEEP_RUN_SCOPE);
    assert_eq!(s.last_error.as_deref(), Some("Network"));
    assert!(is_error_code(s.last_error.as_deref().unwrap()));
    assert_eq!(s.last_success, None);
    assert_eq!(
        s.last_started,
        sweep.last_started(),
        "the sweep's own start"
    );
    assert!(
        read_sync_state(&t.db, &crate::sync::sweep::sweep_scope(&pr_id(3)))
            .unwrap()
            .is_none(),
        "the failed batch left no marker, so the next sweep asks again"
    );
    assert_eq!(
        rec.progress("Sweep"),
        [
            json!({"phase": "Sweep", "org": "", "done": 1, "total": 1, "prs": 0, "failed": 1, "error": "Network"})
        ]
    );
    let stored = all_sync_state_text(&t.db);
    assert!(
        !stored.contains("SECRET") && !stored.contains("ghp_"),
        "{stored}"
    );
    let events = serde_json::to_string(&rec.payloads()).unwrap();
    assert!(
        !events.contains("SECRET") && !events.contains("ghp_"),
        "{events}"
    );
}

#[test]
fn s4_c2_sweep_selection_failure_is_stored_as_database_code_only() {
    let t = temp_db("c2-db");
    let log: Log = Arc::default();
    let org = SeedingSyncer::new(&[1], &log);
    let sweep = SweepPhase::new(FakeSweep::new(SweepAnswer::DbErr));
    let rec = Recorder::new(&log);
    let done = block_on(run_sync_sweeping_with(
        &t.db,
        &org,
        &FakeDetail::default(),
        &sweep,
        &rec,
        IsoClock::at(T0).now_fn(),
    ));
    assert!(done.ok, "still an ok run");
    assert_eq!(done.error, None);
    assert_eq!(done.sweep_error, Some(SyncErrorCode::Database));
    assert_eq!(state(&t.db, RUN_SCOPE).last_error, None);
    let s = state(&t.db, SWEEP_RUN_SCOPE);
    assert_eq!(s.last_error.as_deref(), Some("Database"));
    assert_eq!(s.last_success, None);
    assert_eq!(stored_prs(&t.db), 1, "discovery data kept");
    assert!(!all_sync_state_text(&t.db).contains("SECRET"));
    assert!(
        rec.progress("Sweep").is_empty(),
        "no batch, no sweep progress"
    );
}

#[test]
fn s4_c2_a_later_successful_sweep_clears_the_code_and_keeps_success() {
    let t = temp_db("c2-clear");
    let log: Log = Arc::default();
    let org = SeedingSyncer::new(&[1, 2], &log);
    let failing = SweepPhase::new(GhSweepSyncer(FakeGh {
        fail_sweep: true,
        ..FakeGh::default()
    }));
    let clock = IsoClock::at(T0);
    block_on(run_sync_sweeping_with(
        &t.db,
        &org,
        &NoDetail,
        &failing,
        &Recorder::new(&log),
        clock.now_fn(),
    ));
    org.set_present(&[1]);
    clock.set(T0 + 700);
    block_on(run_sync_sweeping_with(
        &t.db,
        &org,
        &NoDetail,
        &failing,
        &Recorder::new(&log),
        clock.now_fn(),
    ));
    assert_eq!(
        state(&t.db, SWEEP_RUN_SCOPE).last_error.as_deref(),
        Some("Network")
    );

    let ok = SweepPhase::new(GhSweepSyncer(FakeGh {
        remote: [(pr_id(2), "CLOSED")].into_iter().collect(),
        ..FakeGh::default()
    }));
    clock.set(T0 + 1400);
    let done = block_on(run_sync_sweeping_with(
        &t.db,
        &org,
        &NoDetail,
        &ok,
        &Recorder::new(&log),
        clock.now_fn(),
    ));
    assert_eq!(done.sweep_error, None);
    assert_eq!(done.sweep_closed, 1);
    let s = state(&t.db, SWEEP_RUN_SCOPE);
    assert_eq!(s.last_error, None, "cleared");
    assert!(s.last_success.is_some());
    assert_eq!(pr_state(&t.db, 2), "CLOSED");
}

// --- S4 clause 3 (#61, S9): sweep progress and its result appear on the typed sync events without hand-written TS types; generated_bindings_are_up_to_date passes ---

#[test]
fn s4_c3_sweep_rides_the_typed_events_and_old_payloads_still_read() {
    assert_eq!(SyncProgress::NAME, "sync://progress");
    assert_eq!(SyncDone::NAME, "sync://done");
    assert_eq!(
        serde_json::to_value(SyncPhase::Sweep).unwrap(),
        json!("Sweep")
    );
    // A done payload from before #61 reads with the sweep fields defaulted.
    let d: SyncDone = serde_json::from_value(json!({"ok": true, "started_at": "a",
        "finished_at": "b", "error": null, "orgs": [], "detail_prs": 0, "detail_error": null}))
    .unwrap();
    assert_eq!(
        (
            d.sweep_ran,
            d.sweep_closed,
            d.sweep_unverifiable,
            d.sweep_error
        ),
        (false, 0, 0, None)
    );
    let p: SyncProgress = serde_json::from_value(json!({"phase": "Sweep", "org": "",
        "done": 1, "total": 1, "prs": 0, "failed": 0, "error": null}))
    .unwrap();
    assert_eq!(p.phase, SyncPhase::Sweep);
}

#[test]
fn s4_c3_generated_bindings_carry_the_sweep_phase_and_fields() {
    let fresh =
        std::env::temp_dir().join(format!("octoloco-s61-bindings-{}.ts", std::process::id()));
    crate::ipc_builder()
        .export(specta_typescript::Typescript::default(), &fresh)
        .unwrap();
    let ts = std::fs::read_to_string(&fresh).unwrap();
    let _ = std::fs::remove_file(&fresh);
    let committed = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(crate::BINDINGS_PATH),
    )
    .unwrap();
    for needle in [
        "\"Sweep\"",
        "sweep_ran",
        "sweep_closed",
        "sweep_unverifiable",
        "sweep_error",
    ] {
        assert!(ts.contains(needle), "generated bindings lack {needle}");
        assert!(
            committed.contains(needle),
            "src/lib/bindings.ts lacks {needle}"
        );
    }
}

#[test]
fn s4_c3_done_reports_unverifiable_prs_from_the_real_sweep() {
    let t = temp_db("c9-unverifiable");
    let log: Log = Arc::default();
    let org = SeedingSyncer::new(&[1, 2], &log);
    let clock = IsoClock::at(T0);
    let first = SweepPhase::new(GhSweepSyncer(FakeGh::default()));
    block_on(run_sync_sweeping_with(
        &t.db,
        &org,
        &NoDetail,
        &first,
        &Recorder::new(&log),
        clock.now_fn(),
    ));
    org.set_present(&[]);
    clock.set(T0 + 700);
    // PR 1 is now an Issue, PR 2 still open.
    struct IssueGh(FakeGh);
    impl GhClient for IssueGh {
        async fn auth_status(&self) -> Result<String, GhError> {
            self.0.auth_status().await
        }
        async fn viewer(&self) -> Result<Value, GhError> {
            self.0.viewer().await
        }
        async fn graphql(&self, q: &str, v: &[(&str, &str)]) -> Result<Value, GhError> {
            self.0.graphql(q, v).await
        }
        async fn graphql_partial(&self, q: &str, v: &[(&str, &str)]) -> Result<Value, GhError> {
            let mut body = self.0.graphql_partial(q, v).await?;
            let ids = var_ids(v);
            let i = ids.iter().position(|id| *id == pr_id(1)).unwrap();
            body["data"][crate::gh::closure::alias(i)] =
                json!({"__typename": "Issue", "id": pr_id(1)});
            Ok(body)
        }
        async fn rate_limit(&self) -> Result<Value, GhError> {
            self.0.rate_limit().await
        }
        async fn my_teams(&self, p: u32) -> Result<Value, GhError> {
            self.0.my_teams(p).await
        }
    }
    let sweep = SweepPhase::new(GhSweepSyncer(IssueGh(FakeGh::default())));
    let rec = Recorder::new(&log);
    let done = block_on(run_sync_sweeping_with(
        &t.db,
        &org,
        &NoDetail,
        &sweep,
        &rec,
        clock.now_fn(),
    ));
    assert!(done.ok && done.sweep_ran);
    assert_eq!(
        (done.sweep_closed, done.sweep_unverifiable, done.sweep_error),
        (0, 1, None)
    );
    let d = serde_json::to_value(&done).unwrap();
    assert_eq!(d["sweep_unverifiable"], json!(1));
    assert_eq!(d["sweep_error"], Value::Null);
    assert_eq!(
        pr_state(&t.db, 1),
        "OPEN",
        "an unverifiable PR is never closed"
    );
}

// ---- #76 helpers: count sync_state writes, dump every stored value ------

/// Installs AFTER INSERT and AFTER UPDATE triggers on `sync_state` that log
/// every write (an upsert that hits an existing row fires the UPDATE one)
/// into a scratch table, so tests count writes, not rows.
fn log_sync_state_writes(db: &Db) {
    db.write(|c| {
        c.execute_batch(
            "CREATE TABLE test_sync_state_write (op TEXT, scope TEXT, last_error TEXT);
             CREATE TRIGGER test_sync_state_ins AFTER INSERT ON sync_state BEGIN
               INSERT INTO test_sync_state_write VALUES ('insert', NEW.scope, NEW.last_error);
             END;
             CREATE TRIGGER test_sync_state_upd AFTER UPDATE ON sync_state BEGIN
               INSERT INTO test_sync_state_write VALUES ('update', NEW.scope, NEW.last_error);
             END;",
        )?;
        Ok(())
    })
    .unwrap();
}

/// Every logged write to the `sweep` row, in order: (op, last_error).
fn sweep_writes(db: &Db) -> Vec<(String, Option<String>)> {
    db.read(|c| {
        let mut s = c.prepare(
            "SELECT op, last_error FROM test_sync_state_write
             WHERE scope = 'sweep' ORDER BY rowid",
        )?;
        let r = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(r.collect::<Result<Vec<_>, _>>()?)
    })
    .unwrap()
}

/// Every value in every table of the database, as text.
fn all_db_text(db: &Db) -> String {
    db.read(|c| {
        let mut names = c.prepare("SELECT name FROM sqlite_master WHERE type = 'table'")?;
        let tables: Vec<String> = names
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        let mut out = String::new();
        for t in tables {
            let mut s = c.prepare(&format!("SELECT * FROM \"{t}\""))?;
            let n = s.column_count();
            let mut rows = s.query([])?;
            while let Some(row) = rows.next()? {
                for i in 0..n {
                    use rusqlite::types::ValueRef;
                    match row.get_ref(i)? {
                        ValueRef::Text(b) | ValueRef::Blob(b) => {
                            out.push_str(&String::from_utf8_lossy(b));
                        }
                        v => out.push_str(&format!("{v:?}")),
                    }
                    out.push('|');
                }
                out.push('\n');
            }
        }
        Ok(out)
    })
    .unwrap()
}

// --- S4 clause 1 (#76): the sweep error code is written to sync_state once per failed sweep, counting writes and not rows ---

#[test]
fn s4_c1_76_a_failed_two_batch_real_sweep_writes_its_code_once() {
    let t = temp_db("76-c1-batches");
    let log: Log = Arc::default();
    let org = SeedingSyncer::new(&(1..=13).collect::<Vec<_>>(), &log);
    let sweep = SweepPhase::new(GhSweepSyncer(FakeGh {
        fail_sweep: true,
        ..FakeGh::default()
    }));
    let clock = IsoClock::at(T0);
    block_on(run_sync_sweeping_with(
        &t.db,
        &org,
        &NoDetail,
        &sweep,
        &Recorder::new(&log),
        clock.now_fn(),
    ));
    log_sync_state_writes(&t.db);

    // 12 PRs drop out: two batches (10 + 2), both fail.
    org.set_present(&[1]);
    clock.set(T0 + 700);
    let done = block_on(run_sync_sweeping_with(
        &t.db,
        &org,
        &NoDetail,
        &sweep,
        &Recorder::new(&log),
        clock.now_fn(),
    ));
    assert_eq!(sweep.syncer.0.sweep_calls.load(Ordering::SeqCst), 2);
    assert_eq!(done.sweep_error, Some(SyncErrorCode::Network));
    assert_eq!(sweep_run_rows(&t.db), 1, "one row");
    // The first run sent no batch, so this is the row's first write.
    assert_eq!(
        sweep_writes(&t.db),
        [("insert".to_string(), Some("Network".to_string()))],
        "one failed sweep writes its code exactly once"
    );
}

#[test]
fn s4_c1_76_a_failed_selection_writes_database_once() {
    let t = temp_db("76-c1-select");
    let log: Log = Arc::default();
    log_sync_state_writes(&t.db);
    let sweep = SweepPhase::new(FakeSweep::new(SweepAnswer::DbErr));
    let done = block_on(run_sync_sweeping_with(
        &t.db,
        &SeedingSyncer::new(&[1], &log),
        &NoDetail,
        &sweep,
        &Recorder::new(&log),
        IsoClock::at(T0).now_fn(),
    ));
    assert_eq!(done.sweep_error, Some(SyncErrorCode::Database));
    assert_eq!(
        sweep_writes(&t.db),
        [("insert".to_string(), Some("Database".to_string()))],
        "one failed sweep writes its code exactly once"
    );
}

#[test]
fn s4_c1_76_a_panicked_sweep_writes_no_sweep_row() {
    let t = temp_db("76-c1-panic");
    let log: Log = Arc::default();
    log_sync_state_writes(&t.db);
    let sweep = SweepPhase::new(FakeSweep::new(SweepAnswer::Panic));
    block_on(run_sync_sweeping_with(
        &t.db,
        &SeedingSyncer::new(&[1], &log),
        &NoDetail,
        &sweep,
        &Recorder::new(&log),
        IsoClock::at(T0).now_fn(),
    ));
    assert_eq!(sweep_writes(&t.db), [], "a stored row would stamp it");
    assert_eq!(sweep_run_rows(&t.db), 0);
}

// --- S4 clause 2 (#76): after a panic in the sweep phase the in-memory sweep stamp is not left set, so the next successful run sweeps again, and the single-flight flag is released ---

#[test]
fn s4_c2_76_panic_leaves_no_stamp_and_the_next_run_sweeps_again() {
    let t = temp_db("76-c2-stamp");
    let log: Log = Arc::default();
    let org = SeedingSyncer::new(&[1], &log);
    let sweep = SweepPhase::new(FakeSweep::new(SweepAnswer::Panic));
    let clock = IsoClock::at(T0);
    let run = |sweep: &SweepPhase<FakeSweep>| {
        block_on(run_sync_sweeping_with(
            &t.db,
            &org,
            &NoDetail,
            sweep,
            &Recorder::new(&log),
            clock.now_fn(),
        ))
    };
    let done = run(&sweep);
    assert!(done.sweep_ran);
    assert_eq!(sweep.last_started(), None, "no stamp left after the panic");
    assert!(sweep.is_due(&t.db, &epoch_to_iso(T0 + 10)));

    // Seconds later (well inside ten minutes) a successful run sweeps.
    *sweep.syncer.answer.lock().unwrap() = SweepAnswer::Ok;
    clock.set(T0 + 10);
    let done = run(&sweep);
    assert!(done.sweep_ran && done.sweep_error.is_none());
    assert_eq!(sweep.syncer.calls(), 2, "swept again after the panic");
    let stamp = sweep.last_started().expect("stamped by the good sweep");
    assert_eq!(Some(&stamp), sweep.syncer.nows.lock().unwrap().last());

    // A later panic puts back the earlier stamp, not its own.
    *sweep.syncer.answer.lock().unwrap() = SweepAnswer::Panic;
    clock.set(T0 + 700);
    assert!(run(&sweep).sweep_ran);
    assert_eq!(sweep.syncer.calls(), 3);
    assert_eq!(sweep.last_started(), Some(stamp), "previous stamp restored");
    *sweep.syncer.answer.lock().unwrap() = SweepAnswer::Ok;
    clock.set(T0 + 705);
    assert!(
        run(&sweep).sweep_ran,
        "still due: the panicked sweep left no stamp"
    );
    assert_eq!(sweep.syncer.calls(), 4);
}

#[test]
fn s4_c2_76_held_open_panicking_sweep_keeps_single_flight_then_releases() {
    let t = temp_db("76-c2-flight");
    let log: Log = Arc::default();
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let fake = FakeSweep::logged(SweepAnswer::Panic, &log);
    *fake.gate.lock().unwrap() = Some((Arc::clone(&entered), Arc::clone(&release)));
    let r = parts(&t, &log, fake);
    let sched = Arc::new(Scheduler::new(
        ZeroClock,
        FakeAppRunner(Arc::clone(&r)),
        Duration::from_secs(60),
    ));
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .build()
        .unwrap();
    let (first, refusals) = rt.block_on(async {
        let s1 = Arc::clone(&sched);
        let first = tokio::spawn(async move { s1.trigger(Trigger::Manual).await.is_ok() });
        entered.notified().await;
        let mut handles = Vec::new();
        for i in 0..300 {
            let s = Arc::clone(&sched);
            let trig = [Trigger::Manual, Trigger::Focus, Trigger::Interval][i % 3];
            handles.push(tokio::spawn(async move { s.trigger(trig).await.err() }));
        }
        let mut refusals = Vec::new();
        for h in handles {
            refusals.push(h.await.unwrap());
        }
        release.notify_one();
        (first.await.unwrap(), refusals)
    });
    assert!(first, "the run with the panicking sweep finished normally");
    assert_eq!(refusals.len(), 300);
    assert!(
        refusals.iter().all(|r| *r == Some(Refused::AlreadyRunning)),
        "{refusals:?}"
    );
    assert_eq!(r.sweep.syncer.max_in_flight.load(Ordering::SeqCst), 1);
    assert!(!sched.is_running(), "flag released after the panic");
    assert_eq!(r.sweep.last_started(), None, "no stamp left");

    // The next trigger runs at once and sweeps again.
    *r.sweep.syncer.answer.lock().unwrap() = SweepAnswer::Ok;
    assert!(rt.block_on(sched.trigger(Trigger::Manual)).is_ok());
    assert_eq!(r.runs.load(Ordering::SeqCst), 2);
    assert_eq!(r.sweep.syncer.calls(), 2, "swept again");
    assert!(!sched.is_running());
}

// --- S4 clause 3 (#76, S9): a panic in the sweep phase still emits a typed done event with the sweep error as a code only ---

#[test]
fn s4_c3_76_panic_still_emits_one_typed_done_with_a_code_only() {
    let t = temp_db("76-c3-done");
    let log: Log = Arc::default();
    let rec = Recorder::new(&log);
    let sweep = SweepPhase::new(FakeSweep::logged(SweepAnswer::Panic, &log));
    let done = block_on(run_sync_sweeping_with(
        &t.db,
        &SeedingSyncer::new(&[1, 2], &log),
        &FakeDetail {
            log: Some(Arc::clone(&log)),
            ..FakeDetail::default()
        },
        &sweep,
        &rec,
        IsoClock::at(T0).now_fn(),
    ));
    let events: Vec<String> = logged(&log)
        .into_iter()
        .filter(|e| !e.starts_with("discovery:"))
        .collect();
    assert_eq!(
        events,
        [
            "sync://progress:Discovery",
            "detail",
            "sweep",
            "sync://done"
        ],
        "exactly one done after the panicked sweep, no sweep progress"
    );
    // The typed payload: the run is ok, the sweep failed with a code.
    assert!(done.ok, "a sweep panic does not fail the run");
    assert_eq!(done.error, None);
    assert!(done.sweep_ran);
    assert_eq!(done.sweep_error, Some(SyncErrorCode::Database));
    assert_eq!((done.sweep_closed, done.sweep_unverifiable), (0, 0));
    let (name, payload) = rec.payloads().pop().unwrap();
    assert_eq!(name, crate::events::SYNC_DONE);
    assert_eq!(payload["sweep_error"], json!("Database"));
    assert_eq!(serde_json::from_value::<SyncDone>(payload).unwrap(), done);
    assert_eq!(state(&t.db, RUN_SCOPE).last_error, None, "run row ok");

    // The panic text (which carries a token) reaches no table and no event.
    let events = serde_json::to_string(&rec.payloads()).unwrap();
    assert!(
        !events.contains("blew up") && !events.contains("SECRET") && !events.contains("ghp_"),
        "{events}"
    );
    let stored = all_db_text(&t.db);
    assert!(stored.contains("acme"), "the dump sees stored data");
    assert!(
        !stored.contains("blew up") && !stored.contains("SECRET") && !stored.contains("ghp_"),
        "{stored}"
    );
}

// --- S4 clause 1 (#80): dropping or aborting the run future while the sweep is in flight restores the previous in-memory sweep stamp through a drop guard, so the next successful run sweeps again ---

/// Starts one sweeping run, waits until its sweep is parked on the gate,
/// then drops the run future: the sweep is cancelled mid-flight. Returns
/// the stamp seen while the sweep was in flight.
fn cancel_mid_sweep(
    t: &TempDb,
    org: &SeedingSyncer,
    sweep: &SweepPhase<FakeSweep>,
    log: &Log,
    clock: &IsoClock,
) -> Option<String> {
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    *sweep.syncer.gate.lock().unwrap() = Some((Arc::clone(&entered), release));
    let sink = Recorder::new(log);
    block_on(async {
        let run = run_sync_sweeping_with(&t.db, org, &NoDetail, sweep, &sink, clock.now_fn());
        tokio::pin!(run);
        tokio::select! {
            _ = &mut run => panic!("the held-open sweep finished on its own"),
            () = entered.notified() => {}
        }
        // The sweep is parked: its stamp is set. Dropping `run` here
        // cancels it mid-sweep.
        sweep.last_started()
    })
}

#[test]
fn s4_c1_80_dropping_the_run_mid_sweep_restores_the_previous_stamp() {
    let t = temp_db("80-c1-drop");
    let log: Log = Arc::default();
    let org = SeedingSyncer::new(&[1], &log);
    let sweep = SweepPhase::new(FakeSweep::new(SweepAnswer::Ok));
    let clock = IsoClock::at(T0);
    let run = |sweep: &SweepPhase<FakeSweep>| {
        block_on(run_sync_sweeping_with(
            &t.db,
            &org,
            &NoDetail,
            sweep,
            &Recorder::new(&log),
            clock.now_fn(),
        ))
    };

    // No stamp yet: a cancelled first sweep leaves none.
    let in_flight = cancel_mid_sweep(&t, &org, &sweep, &log, &clock);
    assert!(in_flight.is_some(), "stamped while in flight");
    assert_eq!(sweep.syncer.calls(), 1);
    assert_eq!(sweep.last_started(), None, "no stamp left after the drop");
    assert_eq!(sweep_run_rows(&t.db), 0, "nothing stored for the sweep");

    // Seconds later the next successful run sweeps and keeps its stamp.
    clock.set(T0 + 10);
    let done = run(&sweep);
    assert!(done.sweep_ran && done.sweep_error.is_none());
    assert_eq!(
        sweep.syncer.calls(),
        2,
        "swept again after the cancellation"
    );
    let kept = sweep
        .last_started()
        .expect("a finished sweep keeps its stamp");
    assert_eq!(Some(&kept), sweep.syncer.nows.lock().unwrap().last());

    // A later cancelled sweep puts back that earlier stamp, not its own.
    clock.set(T0 + 700);
    let in_flight = cancel_mid_sweep(&t, &org, &sweep, &log, &clock);
    assert_ne!(in_flight, Some(kept.clone()), "the in-flight stamp was new");
    assert_eq!(sweep.syncer.calls(), 3);
    assert_eq!(sweep.last_started(), Some(kept), "previous stamp restored");

    // So the next successful run, seconds later, still sweeps.
    clock.set(T0 + 705);
    assert!(run(&sweep).sweep_ran, "still due after the cancellation");
    assert_eq!(sweep.syncer.calls(), 4);
}

// --- S4 clause 2 (#80): the single-flight flag is released after such a cancellation and 300 concurrent triggers during the held-open sweep still start nothing ---

#[test]
fn s4_c2_80_aborted_held_open_sweep_keeps_single_flight_then_releases() {
    let t = temp_db("80-c2-abort");
    let log: Log = Arc::default();
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let fake = FakeSweep::logged(SweepAnswer::Ok, &log);
    *fake.gate.lock().unwrap() = Some((Arc::clone(&entered), Arc::clone(&release)));
    let r = parts(&t, &log, fake);
    let sched = Arc::new(Scheduler::new(
        ZeroClock,
        FakeAppRunner(Arc::clone(&r)),
        Duration::from_secs(60),
    ));
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap();
    let (first, refusals, running, in_flight) = rt.block_on(async {
        let s1 = Arc::clone(&sched);
        let first = tokio::spawn(async move { s1.trigger(Trigger::Manual).await.is_ok() });
        entered.notified().await;
        let in_flight = r.sweep.last_started();
        let running = sched.is_running();
        let mut handles = Vec::new();
        for i in 0..300 {
            let s = Arc::clone(&sched);
            let trig = [Trigger::Manual, Trigger::Focus, Trigger::Interval][i % 3];
            handles.push(tokio::spawn(async move { s.trigger(trig).await.err() }));
        }
        let mut refusals = Vec::new();
        for h in handles {
            refusals.push(h.await.unwrap());
        }
        // Abort the run while its sweep is still parked.
        first.abort();
        (first.await, refusals, running, in_flight)
    });
    assert!(
        first
            .as_ref()
            .is_err_and(tokio::task::JoinError::is_cancelled),
        "the run was cancelled mid-sweep: {first:?}"
    );
    assert!(running, "in flight during the held-open sweep");
    assert!(in_flight.is_some(), "stamped while in flight");
    assert_eq!(refusals.len(), 300);
    assert!(
        refusals.iter().all(|r| *r == Some(Refused::AlreadyRunning)),
        "{refusals:?}"
    );
    assert_eq!(
        r.runs.load(Ordering::SeqCst),
        1,
        "300 triggers started nothing"
    );
    assert_eq!(r.sweep.syncer.calls(), 1);
    assert_eq!(r.sweep.syncer.max_in_flight.load(Ordering::SeqCst), 1);
    assert!(!sched.is_running(), "flag released after the cancellation");
    assert_eq!(r.sweep.last_started(), None, "no stamp left");
    assert!(
        !logged(&log).iter().any(|e| e == "sync://done"),
        "a cancelled run emits no done"
    );

    // The next trigger runs at once and sweeps again.
    assert!(rt.block_on(sched.trigger(Trigger::Manual)).is_ok());
    assert_eq!(r.runs.load(Ordering::SeqCst), 2);
    assert_eq!(r.sweep.syncer.calls(), 2, "swept again");
    assert!(
        r.sweep.last_started().is_some(),
        "the finished sweep keeps its stamp"
    );
    assert!(!sched.is_running());
}

// --- S4 clause 3 (#80): a normally finished sweep keeps its new stamp and a panic still restores the old one, so the existing sweep tests pass unmodified ---

#[test]
fn s4_c3_80_finished_sweeps_keep_their_stamp_and_a_panic_restores_the_old_one() {
    let t = temp_db("80-c3-keep");
    let log: Log = Arc::default();
    let org = SeedingSyncer::new(&[1], &log);
    let sweep = SweepPhase::new(FakeSweep::new(SweepAnswer::Ok));
    let clock = IsoClock::at(T0);
    let run = |sweep: &SweepPhase<FakeSweep>| {
        block_on(run_sync_sweeping_with(
            &t.db,
            &org,
            &NoDetail,
            sweep,
            &Recorder::new(&log),
            clock.now_fn(),
        ))
    };
    assert!(run(&sweep).sweep_ran);
    let ok_stamp = sweep.last_started().expect("ok sweep keeps its stamp");
    // A sweep that fails with an error (not a panic) also finished: it
    // keeps its new stamp, as before #80.
    *sweep.syncer.answer.lock().unwrap() = SweepAnswer::DbErr;
    clock.set(T0 + 700);
    assert!(run(&sweep).sweep_error.is_some());
    let err_stamp = sweep.last_started().expect("failed sweep keeps its stamp");
    assert_ne!(err_stamp, ok_stamp);
    // A panic puts back the stamp it replaced.
    *sweep.syncer.answer.lock().unwrap() = SweepAnswer::Panic;
    clock.set(T0 + 1400);
    assert!(run(&sweep).sweep_ran);
    assert_eq!(sweep.last_started(), Some(err_stamp), "panic restored");
    assert_eq!(sweep.syncer.calls(), 3);
}

/// The fake detail node carries the files node the detail parser requires.
#[test]
fn fake_detail_node_has_an_empty_files_node() {
    let n = detail_node("PR_kwDOFake0001");
    assert_eq!(n["files"], json!({"totalCount": 0, "nodes": []}));
}

#[test]
fn the_sweep_gap_follows_the_setting_and_never_drops_below_a_minute() {
    use crate::commands::sync::sweep_due_after;
    let last = epoch_to_iso(T0);
    assert!(!sweep_due_after(
        Some(&last),
        &epoch_to_iso(T0 + 1799),
        1800
    ));
    assert!(sweep_due_after(Some(&last), &epoch_to_iso(T0 + 1800), 1800));
    assert!(
        !sweep_due_after(Some(&last), &epoch_to_iso(T0 + 59), 0),
        "floor is 60s"
    );
    assert!(sweep_due_after(Some(&last), &epoch_to_iso(T0 + 60), 0));
}
