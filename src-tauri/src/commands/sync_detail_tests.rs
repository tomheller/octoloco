//! Tests for #46 (S2, S9): a sync run does discovery, then detail sync, in
//! the same single-flight run, emitting typed progress for both phases and
//! recording a detail failure in `sync_state` as an error code only.
//!
//! Everything runs on fakes: a seeding `OrgSyncer` that stores PRs the way
//! discovery does, and a counting fake `GhClient` behind the real
//! `GhDetailSyncer` (so the sync lane's real `sync_details` runs). No gh, no
//! network.

use super::*;
use crate::db::discovery::{DiscoveryBatch, PrRow, RepoRow};
use crate::db::sync_state::is_error_code;
use crate::gh::detail::{alias, batch_query};
use crate::sync::scheduler::{Clock, Refused, Scheduler, SyncRunner, Trigger};
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri_specta::Event;
use tokio::sync::Notify;

const SECRET: &str = "ghp_SECRET_TOKEN_in_gh_stderr";
const REPO: &str = "R_kgDOAppDetail";
const UPDATED: &str = "2026-11-01T10:00:00Z";

fn pr_id(n: u64) -> String {
    format!("PR_kwDOAppDetail{n:04}")
}

/// One ordered log shared by the fakes and the sink, so tests can check
/// what happened in what order.
type Log = Arc<Mutex<Vec<String>>>;

fn push(log: &Log, s: impl Into<String>) {
    log.lock().unwrap().push(s.into());
}

struct TempDb {
    db: Arc<Db>,
    dir: std::path::PathBuf,
}

impl Drop for TempDb {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn temp_db(tag: &str) -> TempDb {
    let dir = std::env::temp_dir().join(format!("octoloco-s46-{tag}-{}", std::process::id()));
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

/// Discovery fake: stores `prs` PRs for each org the way discovery does
/// (`Db::upsert_discovery`) and counts its calls.
struct SeedingSyncer {
    prs: u64,
    calls: AtomicUsize,
    log: Log,
}

impl SeedingSyncer {
    fn new(prs: u64, log: &Log) -> Self {
        Self {
            prs,
            calls: AtomicUsize::new(0),
            log: Arc::clone(log),
        }
    }
}

impl OrgSyncer for SeedingSyncer {
    async fn sync_org(&self, db: &Db, org: &EnabledOrg) -> Result<usize, OrgSyncError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        push(&self.log, format!("discovery:{}", org.login));
        let batch = DiscoveryBatch {
            repos: vec![RepoRow {
                node_id: REPO.into(),
                name: "widgets".into(),
                full_name: "acme/widgets".into(),
                default_branch: None,
                is_archived: false,
            }],
            prs: (1..=self.prs)
                .map(|n| PrRow {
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
                })
                .collect(),
        };
        db.upsert_discovery(org.id, &batch)
            .map_err(OrgSyncError::Db)?;
        Ok(self.prs as usize)
    }
}

/// Counting fake `gh` for batched detail queries. Optionally fails every
/// call with secret-bearing text, and optionally parks each call on a gate
/// (signals `entered`, waits for `release`) so a test can act while a
/// detail call is in flight.
#[derive(Default)]
struct CountingGh {
    fail: bool,
    gate: Option<(Arc<Notify>, Arc<Notify>)>,
    calls: AtomicUsize,
    in_flight: AtomicUsize,
    max_in_flight: AtomicUsize,
    log: Option<Log>,
}

impl CountingGh {
    fn logged(log: &Log) -> Self {
        Self {
            log: Some(Arc::clone(log)),
            ..Self::default()
        }
    }
    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

fn node(id: &str) -> Value {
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

impl GhClient for CountingGh {
    async fn auth_status(&self) -> Result<String, GhError> {
        Err(GhError::Forbidden("unused".into()))
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        Err(GhError::Forbidden("unused".into()))
    }
    async fn graphql(&self, query: &str, vars: &[(&str, &str)]) -> Result<Value, GhError> {
        // Only the read-only, aliased by-node-id detail query reaches gh.
        assert_eq!(query, batch_query(vars.len()).unwrap());
        self.calls.fetch_add(1, Ordering::SeqCst);
        let now = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_in_flight.fetch_max(now, Ordering::SeqCst);
        if let Some(log) = &self.log {
            push(log, "gh:detail");
        }
        if let Some((entered, release)) = &self.gate {
            entered.notify_one();
            release.notified().await;
        }
        self.in_flight.fetch_sub(1, Ordering::SeqCst);
        if self.fail {
            return Err(GhError::Network(SECRET.into()));
        }
        let data: serde_json::Map<String, Value> = vars
            .iter()
            .enumerate()
            .map(|(i, _)| {
                let key = format!("id{i}");
                let id = vars.iter().find(|(k, _)| *k == key).unwrap().1;
                (alias(i), node(id))
            })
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

/// A valid `YYYY-MM-DDTHH:MM:SSZ` clock that advances a second per call.
fn iso_ticker() -> impl Fn() -> String + Send + Sync {
    let n = AtomicU32::new(0);
    move || {
        let s = n.fetch_add(1, Ordering::SeqCst) + 1;
        format!("2026-11-18T12:{:02}:{:02}Z", s / 60, s % 60)
    }
}

fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(f)
}

fn state(db: &Db, scope: &str) -> SyncStateRow {
    read_sync_state(db, scope)
        .unwrap()
        .unwrap_or_else(|| panic!("no sync_state row for {scope}"))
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
        .sync_states()
        .unwrap()
        .into_iter()
        .map(|r| {
            format!(
                "{}|{}|{}|{}|{}|{}",
                r.scope,
                r.last_started.unwrap_or_default(),
                r.last_success.unwrap_or_default(),
                r.last_error.unwrap_or_default(),
                r.cursor.unwrap_or_default(),
                r.etag.unwrap_or_default()
            )
        })
        .collect();
    rows.join("\n")
}

// --- S9 clause 1 (#46): a sync run does discovery then detail sync and emits progress for both ---

#[test]
fn s9_c1_run_does_discovery_then_detail_and_emits_progress_for_both() {
    let t = temp_db("c1-order");
    let log: Log = Arc::default();
    // 12 PRs: two detail batches (MAX_BATCH is 10).
    let org = SeedingSyncer::new(12, &log);
    let detail = GhDetailSyncer(CountingGh::logged(&log));
    let rec = Recorder::new(&log);
    let done = block_on(run_sync_with(&t.db, &org, &detail, &rec, iso_ticker()));

    assert_eq!(
        *log.lock().unwrap(),
        [
            "discovery:acme",
            "sync://progress:Discovery",
            "gh:detail",
            "gh:detail",
            "sync://progress:Detail",
            "sync://progress:Detail",
            "sync://done",
        ],
        "discovery, its progress, then detail in the same run, its progress, then one done"
    );
    assert_eq!(
        rec.progress("Discovery"),
        [
            json!({"phase": "Discovery", "org": "acme", "done": 1, "total": 1, "prs": 12, "failed": 0, "error": null})
        ]
    );
    assert_eq!(
        rec.progress("Detail"),
        [
            json!({"phase": "Detail", "org": "", "done": 1, "total": 2, "prs": 10, "failed": 0, "error": null}),
            json!({"phase": "Detail", "org": "", "done": 2, "total": 2, "prs": 2, "failed": 0, "error": null}),
        ]
    );
    assert!(done.ok);
    assert_eq!(done.detail_prs, 12);
    assert_eq!(done.detail_error, None);
    assert!((1..=12).all(|n| has_detail(&t.db, n)), "detail stored");
    let d = state(&t.db, DETAIL_SCOPE);
    assert!(d.last_success.is_some());
    assert_eq!(d.last_error, None);
    assert_eq!(detail.0.calls(), 2);
}

#[test]
fn s9_c1_unchanged_second_run_still_discovers_but_makes_no_detail_gh_call() {
    let t = temp_db("c1-unchanged");
    let log: Log = Arc::default();
    let org = SeedingSyncer::new(3, &log);
    let detail = GhDetailSyncer(CountingGh::default());
    let first = Recorder::new(&log);
    block_on(run_sync_with(&t.db, &org, &detail, &first, iso_ticker()));
    assert_eq!(detail.0.calls(), 1);
    assert_eq!(first.progress("Detail").len(), 1);

    let second = Recorder::new(&log);
    let done = block_on(run_sync_with(&t.db, &org, &detail, &second, iso_ticker()));
    assert_eq!(org.calls.load(Ordering::SeqCst), 2, "discovery ran again");
    assert_eq!(detail.0.calls(), 1, "S2: nothing changed, no detail fetch");
    assert_eq!(second.progress("Discovery").len(), 1);
    assert!(
        second.progress("Detail").is_empty(),
        "no batches, no detail progress"
    );
    assert!(done.ok);
    assert_eq!(done.detail_prs, 0);
}

#[test]
fn s9_c1_detail_progress_events_use_the_typed_sync_progress_event() {
    assert_eq!(SyncProgress::NAME, "sync://progress");
    let fresh =
        std::env::temp_dir().join(format!("octoloco-s46-bindings-{}.ts", std::process::id()));
    crate::ipc_builder()
        .export(specta_typescript::Typescript::default(), &fresh)
        .unwrap();
    let ts = std::fs::read_to_string(&fresh).unwrap();
    let _ = std::fs::remove_file(&fresh);
    for needle in [
        "export type SyncPhase",
        "\"Discovery\"",
        "\"Detail\"",
        "detail_error",
        "detail_prs",
    ] {
        assert!(ts.contains(needle), "generated bindings lack {needle}");
    }
}

#[test]
fn s9_c1_payloads_without_phase_or_detail_fields_read_as_discovery() {
    let p: SyncProgress = serde_json::from_value(
        json!({"org": "acme", "done": 1, "total": 1, "prs": 0, "failed": 0, "error": null}),
    )
    .unwrap();
    assert_eq!(p.phase, SyncPhase::Discovery);
    let d: SyncDone = serde_json::from_value(
        json!({"ok": true, "started_at": "a", "finished_at": "b", "error": null, "orgs": []}),
    )
    .unwrap();
    assert_eq!((d.detail_prs, d.detail_error), (0, None));
}

// --- S9 clause 2 (#46): a detail failure is recorded in sync_state as an error code only and keeps the data discovery stored ---

#[test]
fn s9_c2_detail_failure_records_code_only_and_keeps_discovery_data() {
    let t = temp_db("c2-fail");
    let log: Log = Arc::default();
    let org = SeedingSyncer::new(3, &log);
    let detail = GhDetailSyncer(CountingGh {
        fail: true,
        ..CountingGh::default()
    });
    let rec = Recorder::new(&log);
    let done = block_on(run_sync_with(&t.db, &org, &detail, &rec, iso_ticker()));

    // Discovery's data and bookkeeping are kept.
    assert_eq!(stored_prs(&t.db), 3, "discovered PRs stay stored");
    let disc = state(&t.db, &org_scope("acme"));
    assert!(disc.last_success.is_some());
    assert_eq!(disc.last_error, None, "discovery itself succeeded");
    assert!(done.orgs[0].ok);
    assert_eq!(done.orgs[0].prs, 3);
    assert!(
        !(1..=3).any(|n| has_detail(&t.db, n)),
        "failed batch stored nothing"
    );

    // The detail failure is a code only.
    let d = state(&t.db, DETAIL_SCOPE);
    assert_eq!(d.last_error.as_deref(), Some("Network"));
    assert!(is_error_code(d.last_error.as_deref().unwrap()));
    assert_eq!(d.last_success, None);
    assert_eq!(
        state(&t.db, RUN_SCOPE).last_error.as_deref(),
        Some("Network")
    );
    assert!(!done.ok);
    assert_eq!(done.error, None, "not a run-level failure");
    assert_eq!(done.detail_error, Some(SyncErrorCode::Network));
    assert_eq!(
        rec.progress("Detail"),
        [
            json!({"phase": "Detail", "org": "", "done": 1, "total": 1, "prs": 0, "failed": 1, "error": "Network"})
        ]
    );

    // No gh text or token anywhere it could leak.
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
fn s9_c2_detail_failure_keeps_previous_detail_success_and_a_later_success_clears_it() {
    let t = temp_db("c2-keep");
    let log: Log = Arc::default();
    let org = SeedingSyncer::new(1, &log);
    let ok = GhDetailSyncer(CountingGh::default());
    block_on(run_sync_with(
        &t.db,
        &org,
        &ok,
        &Recorder::new(&log),
        iso_ticker(),
    ));
    let first = state(&t.db, DETAIL_SCOPE).last_success;
    assert!(first.is_some());

    // Force the PR to be selected again, then fail its fetch.
    t.db.write(|c| {
        c.execute("DELETE FROM sync_state WHERE scope LIKE 'detail:%'", [])?;
        Ok(())
    })
    .unwrap();
    let bad = GhDetailSyncer(CountingGh {
        fail: true,
        ..CountingGh::default()
    });
    let late = || "2026-11-19T00:00:00Z".to_string();
    block_on(run_sync_with(&t.db, &org, &bad, &Recorder::new(&log), late));
    let d = state(&t.db, DETAIL_SCOPE);
    assert_eq!(d.last_error.as_deref(), Some("Network"));
    assert_eq!(d.last_success, first, "previous success kept");
    assert_eq!(stored_prs(&t.db), 1);

    block_on(run_sync_with(
        &t.db,
        &org,
        &ok,
        &Recorder::new(&log),
        iso_ticker(),
    ));
    assert_eq!(state(&t.db, DETAIL_SCOPE).last_error, None, "cleared");
}

/// A detail phase whose selection read fails (DB error with free text).
struct BrokenDetail;

impl DetailSyncer for BrokenDetail {
    async fn sync_details(&self, _db: &Db, _now: &str) -> Result<DetailRun, DbError> {
        Err(DbError::InvalidOrgLogin(SECRET.into()))
    }
}

#[test]
fn s9_c2_detail_selection_failure_is_recorded_as_database_code() {
    let t = temp_db("c2-db");
    let log: Log = Arc::default();
    let org = SeedingSyncer::new(2, &log);
    let rec = Recorder::new(&log);
    let done = block_on(run_sync_with(
        &t.db,
        &org,
        &BrokenDetail,
        &rec,
        iso_ticker(),
    ));
    assert_eq!(done.detail_error, Some(SyncErrorCode::Database));
    assert_eq!(
        state(&t.db, DETAIL_SCOPE).last_error.as_deref(),
        Some("Database")
    );
    assert_eq!(stored_prs(&t.db), 2, "discovery data kept");
    assert!(!all_sync_state_text(&t.db).contains("SECRET"));
    assert!(rec.progress("Detail").is_empty());
}

// --- S9 clause 3 (#46): detail sync runs inside the same single-flight run, never as a second concurrent sync ---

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
    detail: GhDetailSyncer<CountingGh>,
    sink: Recorder,
    runs: AtomicUsize,
}

/// The scheduler body under test: exactly what `AppSyncRunner::run` does
/// (one `run_sync_with` call), with fakes in place of gh and Tauri.
struct FakeAppRunner(Arc<Parts>);

impl SyncRunner for FakeAppRunner {
    type Error = std::convert::Infallible;
    async fn run(&self) -> Result<(), Self::Error> {
        let p = &self.0;
        p.runs.fetch_add(1, Ordering::SeqCst);
        run_sync_with(&p.db, &p.org, &p.detail, &p.sink, iso_ticker()).await;
        Ok(())
    }
}

#[test]
fn s9_c3_detail_runs_inside_the_single_flight_run_and_triggers_during_it_are_refused() {
    let t = temp_db("c3-flight");
    let log: Log = Arc::default();
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let r = Arc::new(Parts {
        db: Arc::clone(&t.db),
        org: SeedingSyncer::new(3, &log),
        detail: GhDetailSyncer(CountingGh {
            gate: Some((Arc::clone(&entered), Arc::clone(&release))),
            log: Some(Arc::clone(&log)),
            ..CountingGh::default()
        }),
        sink: Recorder::new(&log),
        runs: AtomicUsize::new(0),
    });
    let runner = FakeAppRunner(Arc::clone(&r));
    let sched = Arc::new(Scheduler::new(ZeroClock, runner, Duration::from_secs(60)));

    let s1 = Arc::clone(&sched);
    let first = async move { s1.trigger(Trigger::Manual).await };
    let probe = async {
        // The detail gh call is in flight (discovery already finished).
        entered.notified().await;
        let running = sched.is_running();
        let manual = sched.trigger(Trigger::Manual).await;
        let focus = sched.trigger(Trigger::Focus).await;
        let interval = sched.trigger(Trigger::Interval).await;
        release.notify_one();
        (running, manual, focus, interval)
    };
    let (r1, (running, manual, focus, interval)) = block_on(async { tokio::join!(first, probe) });

    assert!(matches!(r1, Ok(Ok(()))));
    assert!(
        running,
        "the scheduler's run is still in flight during detail sync"
    );
    assert!(matches!(manual, Err(Refused::AlreadyRunning)));
    assert!(matches!(focus, Err(Refused::AlreadyRunning)));
    assert!(matches!(interval, Err(Refused::AlreadyRunning)));
    assert!(!sched.is_running(), "released once detail finished");

    assert_eq!(r.runs.load(Ordering::SeqCst), 1, "one scheduler run");
    assert_eq!(r.org.calls.load(Ordering::SeqCst), 1, "one discovery");
    assert_eq!(r.detail.0.calls(), 1, "one detail fetch");
    assert_eq!(r.detail.0.max_in_flight.load(Ordering::SeqCst), 1);
    let events: Vec<String> = log
        .lock()
        .unwrap()
        .iter()
        .filter(|e| !e.starts_with("discovery:"))
        .cloned()
        .collect();
    assert_eq!(
        events,
        [
            "sync://progress:Discovery",
            "gh:detail",
            "sync://progress:Detail",
            "sync://done",
        ],
        "both phases inside one run with exactly one done"
    );
    assert!((1..=3).all(|n| has_detail(&t.db, n)));
}

#[test]
fn s9_c3_every_new_run_does_both_phases_again_and_never_overlaps() {
    let t = temp_db("c3-again");
    let log: Log = Arc::default();
    let r = Arc::new(Parts {
        db: Arc::clone(&t.db),
        org: SeedingSyncer::new(2, &log),
        detail: GhDetailSyncer(CountingGh::default()),
        sink: Recorder::new(&log),
        runs: AtomicUsize::new(0),
    });
    let runner = FakeAppRunner(Arc::clone(&r));
    let sched = Arc::new(Scheduler::new(ZeroClock, runner, Duration::from_secs(60)));
    block_on(async {
        assert!(sched.trigger(Trigger::Manual).await.is_ok());
        // Make both PRs changed again so the second run fetches detail.
        t.db.write(|c| {
            c.execute("DELETE FROM sync_state WHERE scope LIKE 'detail:%'", [])?;
            Ok(())
        })
        .unwrap();
        assert!(sched.trigger(Trigger::Manual).await.is_ok());
    });
    assert_eq!(r.runs.load(Ordering::SeqCst), 2);
    assert_eq!(r.org.calls.load(Ordering::SeqCst), 2);
    assert_eq!(r.detail.0.calls(), 2);
    assert_eq!(r.detail.0.max_in_flight.load(Ordering::SeqCst), 1);
    let dones = r
        .sink
        .payloads()
        .iter()
        .filter(|(n, _)| n == "sync://done")
        .count();
    assert_eq!(
        dones, 2,
        "one done per run, none from a separate detail sync"
    );
}

// --- I1 clause 1 (#58): detail sync recomputes pr_derived through the inbox hook in the batch's transaction; a failing recompute rolls the whole batch back ---

fn derived(db: &Db) -> Vec<(String, String, String, String)> {
    db.read(|c| {
        let mut s =
            c.prepare("SELECT pr_id, my_role, bucket, computed_at FROM pr_derived ORDER BY pr_id")?;
        let r = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        Ok(r.collect::<Result<Vec<_>, _>>()?)
    })
    .unwrap()
}

fn detail_versions(db: &Db) -> i64 {
    let n = db
        .sync_states()
        .unwrap()
        .iter()
        .filter(|r| r.scope.starts_with("detail:"))
        .count();
    i64::try_from(n).unwrap()
}

/// Makes the real recompute fail inside SQLite for `pr` (every PR when
/// `None`): any `pr_derived` write for it aborts.
fn break_recompute(db: &Db, pr: Option<&str>) {
    let when = pr.map_or(String::new(), |p| format!("WHEN NEW.pr_id = '{p}'"));
    db.write(|c| {
        c.execute_batch(&format!(
            "CREATE TRIGGER fail_recompute BEFORE INSERT ON pr_derived {when}
             BEGIN SELECT RAISE(ABORT, 'recompute failed'); END;"
        ))?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn i1_c1_detail_sync_recomputes_pr_derived_for_every_stored_batch_pr() {
    let t = temp_db("i1c1-derive");
    let log: Log = Arc::default();
    let org = SeedingSyncer::new(12, &log);
    let detail = GhDetailSyncer(CountingGh::default());
    let rec = Recorder::new(&log);
    assert!(derived(&t.db).is_empty(), "discovery alone derives nothing");
    let done = block_on(run_sync_with(&t.db, &org, &detail, &rec, iso_ticker()));
    assert!(done.ok, "{done:?}");

    let rows = derived(&t.db);
    let ids: Vec<String> = rows.iter().map(|r| r.0.clone()).collect();
    assert_eq!(ids, (1..=12).map(pr_id).collect::<Vec<_>>());
    // Derived against the stored viewer ('me', the account): alice's PRs
    // that never involve me are NONE / WAITING.
    assert!(
        rows.iter().all(|r| r.1 == "NONE" && r.2 == "WAITING"),
        "{rows:?}"
    );
    // Stamped with the detail phase's time, i.e. in the same run.
    let d = state(&t.db, DETAIL_SCOPE);
    let started = d.last_started.unwrap();
    assert!(rows.iter().all(|r| r.3 >= started), "{rows:?} vs {started}");
}

#[test]
fn i1_c1_recompute_derives_as_the_stored_viewer() {
    // The stored viewer (the account login, no `me` row yet) is the PRs'
    // author, so the hook derives them as AUTHOR.
    let t = temp_db("i1c1-sametx");
    t.db.write(|c| {
        c.execute("UPDATE account SET login = 'alice' WHERE id = 1", [])?;
        Ok(())
    })
    .unwrap();
    let log: Log = Arc::default();
    let org = SeedingSyncer::new(1, &log);
    let detail = GhDetailSyncer(CountingGh::default());
    let rec = Recorder::new(&log);
    let done = block_on(run_sync_with(&t.db, &org, &detail, &rec, iso_ticker()));
    assert!(done.ok);
    let rows = derived(&t.db);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, pr_id(1));
    assert_eq!(
        rows[0].1, "AUTHOR",
        "derived as the stored viewer: {rows:?}"
    );
}

#[test]
fn i1_c1_failing_recompute_rolls_the_whole_batch_back() {
    let t = temp_db("i1c1-rollback");
    break_recompute(&t.db, None);
    let log: Log = Arc::default();
    let org = SeedingSyncer::new(3, &log);
    let detail = GhDetailSyncer(CountingGh::default());
    let rec = Recorder::new(&log);
    let done = block_on(run_sync_with(&t.db, &org, &detail, &rec, iso_ticker()));

    assert_eq!(detail.0.calls(), 1, "the batch was fetched");
    assert!(!done.ok);
    assert_eq!(done.detail_prs, 0);
    assert_eq!(done.detail_error, Some(SyncErrorCode::Database));
    assert!((1..=3).all(|n| !has_detail(&t.db, n)), "no detail row kept");
    assert_eq!(detail_versions(&t.db), 0, "no per-PR version kept");
    assert!(derived(&t.db).is_empty());
    let fetched: i64 =
        t.db.read(|c| {
            Ok(c.query_row(
                "SELECT COUNT(*) FROM pull_request WHERE detail_fetched_at IS NOT NULL",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(fetched, 0, "detail_fetched_at rolled back too");
    assert_eq!(stored_prs(&t.db), 3, "discovery's rows are untouched");
    assert_eq!(
        state(&t.db, DETAIL_SCOPE).last_error.as_deref(),
        Some("Database")
    );
    assert!(!all_sync_state_text(&t.db).contains("recompute failed"));
}

#[test]
fn i1_c1_failing_recompute_for_one_pr_rolls_back_only_its_batch() {
    // 12 PRs: batch 1 is PRs 1..=10, batch 2 is 11 and 12. Recompute fails
    // for PR 12 only, so all of batch 2 (PR 11 too) is rolled back and
    // batch 1 is kept.
    let t = temp_db("i1c1-onebatch");
    break_recompute(&t.db, Some(&pr_id(12)));
    let log: Log = Arc::default();
    let org = SeedingSyncer::new(12, &log);
    let detail = GhDetailSyncer(CountingGh::default());
    let rec = Recorder::new(&log);
    let done = block_on(run_sync_with(&t.db, &org, &detail, &rec, iso_ticker()));

    assert_eq!(done.detail_prs, 10);
    assert_eq!(done.detail_error, Some(SyncErrorCode::Database));
    assert!((1..=10).all(|n| has_detail(&t.db, n)));
    assert!(!has_detail(&t.db, 11) && !has_detail(&t.db, 12));
    let ids: Vec<String> = derived(&t.db).into_iter().map(|r| r.0).collect();
    assert_eq!(ids, (1..=10).map(pr_id).collect::<Vec<_>>());
    assert_eq!(detail_versions(&t.db), 10);
    let p = rec.progress("Detail");
    assert_eq!(p[1]["error"], json!("Database"), "{p:?}");
}

/// The fake detail node carries the files node the detail parser requires.
#[test]
fn fake_detail_node_has_an_empty_files_node() {
    let n = node("PR_kwDOFake0001");
    assert_eq!(n["files"], json!({"totalCount": 0, "nodes": []}));
}
