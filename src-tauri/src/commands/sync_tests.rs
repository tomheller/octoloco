//! Tests for S9 (#20): sync events, `sync_state` bookkeeping, and the
//! generated bindings for the event payloads.

use super::*;
use crate::events::{SYNC_DONE, SYNC_PROGRESS};
use crate::gh::client::FixtureGhClient;
use serde::Serialize;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use tauri_specta::Event;

const SECRET: &str = "ghp_SECRET_TOKEN_in_stderr";

type Row = Option<SyncStateRow>;

/// Records every emitted event as (name, JSON payload, run `sync_state` row
/// at emit time).
struct Recorder<'a> {
    db: &'a Db,
    seen: RefCell<Vec<(String, Value, Row)>>,
}

impl<'a> Recorder<'a> {
    fn new(db: &'a Db) -> Self {
        Self {
            db,
            seen: RefCell::new(Vec::new()),
        }
    }
    fn names(&self) -> Vec<String> {
        self.seen.borrow().iter().map(|e| e.0.clone()).collect()
    }
    fn payloads(&self) -> Vec<Value> {
        self.seen.borrow().iter().map(|e| e.1.clone()).collect()
    }
}

impl EventSink for Recorder<'_> {
    fn emit<E: Event + Serialize + Clone>(&self, event: &E) {
        let state = read_sync_state(self.db, RUN_SCOPE).unwrap();
        self.seen.borrow_mut().push((
            E::NAME.to_string(),
            serde_json::to_value(event).unwrap(),
            state,
        ));
    }
}

#[derive(Clone, Copy)]
enum Fake {
    Ok(usize),
    Network,
    MissingNode,
}

struct FakeSyncer(HashMap<&'static str, Fake>);

impl OrgSyncer for FakeSyncer {
    async fn sync_org(&self, _db: &Db, org: &EnabledOrg) -> Result<usize, OrgSyncError> {
        match self.0[org.login.as_str()] {
            Fake::Ok(n) => Ok(n),
            Fake::Network => Err(OrgSyncError::Gh(GhError::Network(SECRET.into()))),
            Fake::MissingNode => Err(OrgSyncError::MissingNodeId { pr: SECRET.into() }),
        }
    }
}

fn syncer(entries: &[(&'static str, Fake)]) -> FakeSyncer {
    FakeSyncer(entries.iter().copied().collect())
}

struct TempDb {
    db: Db,
    dir: std::path::PathBuf,
}

impl Drop for TempDb {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn temp_db(tag: &str, orgs: &[(i64, &str, bool)]) -> TempDb {
    let dir = std::env::temp_dir().join(format!("octoloco-s9-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("t.db")).unwrap();
    db.write(|c| {
        c.execute("INSERT INTO account (id, login) VALUES (1, 'me')", [])?;
        for (id, login, enabled) in orgs {
            c.execute(
                "INSERT INTO org (id, account_id, login, enabled) VALUES (?1, 1, ?2, ?3)",
                rusqlite::params![id, login, enabled],
            )?;
        }
        Ok(())
    })
    .unwrap();
    TempDb { db, dir }
}

/// Deterministic clock: T01, T02, ...
fn ticker() -> impl Fn() -> String {
    let n = Cell::new(0);
    move || {
        n.set(n.get() + 1);
        format!("T{:02}", n.get())
    }
}

fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(f)
}

fn row(db: &Db, scope: &str) -> (Option<String>, Option<String>, Option<String>) {
    read_sync_state(db, scope)
        .unwrap()
        .map(|r| (r.last_started, r.last_success, r.last_error))
        .unwrap_or_else(|| panic!("no sync_state row for {scope}"))
}

fn keys(v: &Value) -> Vec<String> {
    let mut k: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
    k.sort();
    k
}

// --- S9 clause 1 (#20): emits sync://progress and sync://done with typed payloads ---

#[test]
fn s9_event_names_are_sync_progress_and_sync_done() {
    assert_eq!(SyncProgress::NAME, "sync://progress");
    assert_eq!(SyncDone::NAME, "sync://done");
    assert_eq!(SYNC_PROGRESS, SyncProgress::NAME);
    assert_eq!(SYNC_DONE, SyncDone::NAME);
}

#[test]
fn s9_run_emits_progress_per_org_then_one_done() {
    let t = temp_db(
        "emit",
        &[(1, "acme", true), (2, "beta", true), (3, "off", false)],
    );
    let rec = Recorder::new(&t.db);
    let s = syncer(&[("acme", Fake::Ok(3)), ("beta", Fake::Network)]);
    let done = block_on(run_sync_with(&t.db, &s, &NoDetail, &rec, ticker()));

    assert_eq!(
        rec.names(),
        ["sync://progress", "sync://progress", "sync://done"],
        "one progress per enabled org, then done"
    );
    let p = rec.payloads();
    assert_eq!(
        p[0],
        json!({"phase": "Discovery", "org": "acme", "done": 1, "total": 2, "prs": 3, "failed": 0, "error": null})
    );
    assert_eq!(
        p[1],
        json!({"phase": "Discovery", "org": "beta", "done": 2, "total": 2, "prs": 0, "failed": 1, "error": "Network"})
    );
    assert_eq!(
        keys(&p[2]),
        [
            "detail_error",
            "detail_prs",
            "error",
            "finished_at",
            "ok",
            "orgs",
            "started_at",
            // #61: additive sweep result fields (no sweep in run_sync_with).
            "sweep_closed",
            "sweep_error",
            "sweep_ran",
            "sweep_unverifiable"
        ]
    );
    assert_eq!(p[2]["ok"], json!(false));
    assert_eq!(p[2]["error"], Value::Null, "org failures are per org");
    assert_eq!(
        p[2]["orgs"],
        json!([
            {"org": "acme", "ok": true, "prs": 3, "error": null},
            {"org": "beta", "ok": false, "prs": 0, "error": "Network"}
        ])
    );
    assert_eq!(serde_json::to_value(&done).unwrap(), p[2]);
}

#[test]
fn s9_all_ok_run_reports_ok_done() {
    let t = temp_db("allok", &[(1, "acme", true)]);
    let rec = Recorder::new(&t.db);
    let done = block_on(run_sync_with(
        &t.db,
        &syncer(&[("acme", Fake::Ok(2))]),
        &NoDetail,
        &rec,
        ticker(),
    ));
    assert!(done.ok);
    assert_eq!(rec.names(), ["sync://progress", "sync://done"]);
    assert_eq!(rec.payloads()[1]["ok"], json!(true));
}

#[test]
fn s9_run_with_no_orgs_still_emits_done() {
    let t = temp_db("none", &[]);
    let rec = Recorder::new(&t.db);
    let done = block_on(run_sync_with(
        &t.db,
        &syncer(&[]),
        &NoDetail,
        &rec,
        ticker(),
    ));
    assert_eq!(rec.names(), ["sync://done"]);
    assert!(done.ok);
    assert!(done.orgs.is_empty());
}

#[test]
fn s9_event_payloads_carry_codes_not_secrets() {
    let t = temp_db("leak", &[(1, "acme", true), (2, "beta", true)]);
    let rec = Recorder::new(&t.db);
    let s = syncer(&[("acme", Fake::Network), ("beta", Fake::MissingNode)]);
    block_on(run_sync_with(&t.db, &s, &NoDetail, &rec, ticker()));
    let all = serde_json::to_string(&rec.payloads()).unwrap();
    assert!(!all.contains("SECRET"), "leak in {all}");
    assert!(all.contains("\"MissingNodeId\""), "{all}");
    let stored: Vec<String> =
        t.db.sync_states()
            .unwrap()
            .into_iter()
            .map(|r| r.last_error.unwrap_or_default())
            .collect();
    assert!(stored.iter().all(|e| !e.contains("SECRET")), "{stored:?}");
}

#[test]
fn s9_real_gh_syncer_maps_gh_failure_to_a_code() {
    let t = temp_db("real", &[(1, "acme", true)]);
    let rec = Recorder::new(&t.db);
    let gh = GhOrgSyncer(FixtureGhClient {
        files: HashMap::new(),
    });
    let done = block_on(run_sync_with(&t.db, &gh, &NoDetail, &rec, ticker()));
    assert_eq!(done.orgs[0].error, Some(SyncErrorCode::Parse));
    let all = serde_json::to_string(&rec.payloads()).unwrap();
    assert!(!all.contains("fixture"), "raw gh error text leaked: {all}");
}

#[test]
fn s9_every_gh_error_maps_to_its_code() {
    let table = [
        (GhError::GhMissing, SyncErrorCode::GhMissing),
        (GhError::NotAuthenticated, SyncErrorCode::NotAuthenticated),
        (
            GhError::RateLimited { reset: 7 },
            SyncErrorCode::RateLimited,
        ),
        (GhError::Network(SECRET.into()), SyncErrorCode::Network),
        (
            GhError::GraphQl(vec![SECRET.into()]),
            SyncErrorCode::GraphQl,
        ),
        (GhError::Parse(SECRET.into()), SyncErrorCode::Parse),
        (GhError::Forbidden(SECRET.into()), SyncErrorCode::Forbidden),
    ];
    for (err, want) in table {
        assert_eq!(SyncErrorCode::from(&OrgSyncError::Gh(err.clone())), want);
        let json = serde_json::to_string(&want).unwrap();
        assert_eq!(json, format!("\"{}\"", want.as_str()));
    }
}

// --- S9 clause 2 (#20): stores sync_state after each run ---

#[test]
fn s9_successful_run_stores_sync_state_for_run_and_each_org() {
    let t = temp_db("state-ok", &[(1, "acme", true), (2, "beta", true)]);
    let rec = Recorder::new(&t.db);
    let s = syncer(&[("acme", Fake::Ok(1)), ("beta", Fake::Ok(0))]);
    block_on(run_sync_with(&t.db, &s, &NoDetail, &rec, ticker()));
    // T01 run start; acme T02..T03; beta T04..T05; detail T06..T07; run
    // end T08.
    assert_eq!(
        row(&t.db, "discovery:acme"),
        (Some("T02".into()), Some("T03".into()), None)
    );
    assert_eq!(
        row(&t.db, "discovery:beta"),
        (Some("T04".into()), Some("T05".into()), None)
    );
    assert_eq!(
        row(&t.db, RUN_SCOPE),
        (Some("T01".into()), Some("T08".into()), None)
    );
}

#[test]
fn s9_failed_run_stores_error_and_keeps_last_success() {
    let t = temp_db("state-fail", &[(1, "acme", true)]);
    let rec = Recorder::new(&t.db);
    block_on(run_sync_with(
        &t.db,
        &syncer(&[("acme", Fake::Ok(1))]),
        &NoDetail,
        &rec,
        ticker(),
    ));
    let clock = || "U".to_string();
    block_on(run_sync_with(
        &t.db,
        &syncer(&[("acme", Fake::Network)]),
        &NoDetail,
        &rec,
        clock,
    ));
    assert_eq!(
        row(&t.db, "discovery:acme"),
        (Some("U".into()), Some("T03".into()), Some("Network".into())),
        "failure recorded, previous success kept"
    );
    assert_eq!(
        row(&t.db, RUN_SCOPE),
        (Some("U".into()), Some("T06".into()), Some("Network".into()))
    );
    // A later success clears the error.
    block_on(run_sync_with(
        &t.db,
        &syncer(&[("acme", Fake::Ok(1))]),
        &NoDetail,
        &rec,
        || "V".to_string(),
    ));
    assert_eq!(
        row(&t.db, RUN_SCOPE),
        (Some("V".into()), Some("V".into()), None)
    );
}

#[test]
fn s9_sync_state_is_written_before_done_is_emitted() {
    let t = temp_db("order", &[(1, "acme", true)]);
    let rec = Recorder::new(&t.db);
    block_on(run_sync_with(
        &t.db,
        &syncer(&[("acme", Fake::Network)]),
        &NoDetail,
        &rec,
        ticker(),
    ));
    let seen = rec.seen.borrow();
    let (name, _, state) = seen.last().unwrap();
    assert_eq!(name, "sync://done");
    let state = state
        .clone()
        .expect("sync_state row exists when done fires");
    assert_eq!(state.last_error.as_deref(), Some("Network"));
}

#[test]
fn s9_run_that_cannot_list_orgs_is_still_recorded() {
    let t = temp_db("noorgs", &[(1, "acme", true)]);
    t.db.write(|c| {
        c.execute_batch("PRAGMA foreign_keys = OFF; ALTER TABLE org RENAME TO org_gone;")?;
        Ok(())
    })
    .unwrap();
    let rec = Recorder::new(&t.db);
    let done = block_on(run_sync_with(
        &t.db,
        &syncer(&[]),
        &NoDetail,
        &rec,
        ticker(),
    ));
    assert!(!done.ok);
    assert_eq!(done.error, Some(SyncErrorCode::Database));
    assert_eq!(rec.names(), ["sync://done"]);
    assert_eq!(
        row(&t.db, RUN_SCOPE),
        (Some("T01".into()), None, Some("Database".into()))
    );
}

// --- S9 clause 3 (#20): bindings.ts is regenerated and includes the event payload types ---

const EVENT_BINDING_NEEDLES: &[&str] = &[
    "\"sync://progress\"",
    "\"sync://done\"",
    "export type SyncProgress",
    "export type SyncDone",
    "export type OrgSyncResult",
    "export type SyncErrorCode",
    "syncProgress",
    "syncDone",
    "finished_at",
    "failed",
];

#[test]
fn s9_ipc_builder_registers_both_sync_events() {
    let fresh =
        std::env::temp_dir().join(format!("octoloco-s9-bindings-{}.ts", std::process::id()));
    crate::ipc_builder()
        .export(specta_typescript::Typescript::default(), &fresh)
        .unwrap();
    let ts = std::fs::read_to_string(&fresh).unwrap();
    let _ = std::fs::remove_file(&fresh);
    for needle in EVENT_BINDING_NEEDLES {
        assert!(ts.contains(needle), "generated bindings lack {needle}");
    }
}

#[test]
fn s9_committed_bindings_include_event_payload_types() {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(crate::BINDINGS_PATH);
    let ts = std::fs::read_to_string(path).unwrap();
    for needle in EVENT_BINDING_NEEDLES {
        assert!(ts.contains(needle), "src/lib/bindings.ts lacks {needle}");
    }
}

// --- #47 shared fixtures: failing detail and sweep phases, full rows ---

/// A detail phase that fails before any batch (its error holds gh-like text).
struct FailingDetail;

impl DetailSyncer for FailingDetail {
    async fn sync_details(&self, _db: &Db, _now: &str) -> Result<DetailRun, DbError> {
        Err(DbError::InvalidSyncErrorCode(SECRET.into()))
    }
}

/// A sweep that fails before any batch (its error holds gh-like text).
struct FailingSweep;

impl SweepSyncer for FailingSweep {
    async fn sweep(&self, _db: &Db, _now: &str) -> Result<SweepRun, DbError> {
        Err(DbError::InvalidSyncErrorCode(SECRET.into()))
    }
}

/// Every stored `sync_state` row, all columns, as the db layer reads them.
fn all_rows(db: &Db) -> Vec<String> {
    db.sync_states()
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
        .collect()
}

/// ISO clock within hour `h`: 2026-11-19Th:00:01Z, ...:02Z, ...
fn hour_clock(h: u32) -> impl Fn() -> String {
    let n = Cell::new(0);
    move || {
        n.set(n.get() + 1);
        format!("2026-11-19T{h:02}:00:{:02}Z", n.get())
    }
}

/// A success run (it sweeps), a failure run (discovery and detail fail)
/// and a run whose sweep fails before any batch, on one database. Returns
/// every event payload and the stored rows after each run.
fn success_then_failure_runs(tag: &str) -> (Vec<Value>, Vec<Vec<String>>) {
    let t = temp_db(tag, &[(1, "acme", true), (2, "beta", true)]);
    let rec = Recorder::new(&t.db);
    let ok = syncer(&[("acme", Fake::Ok(2)), ("beta", Fake::Ok(0))]);
    let mut rows = Vec::new();
    block_on(run_sync_sweeping_with(
        &t.db,
        &ok,
        &NoDetail,
        &SweepPhase::new(NoSweep),
        &rec,
        hour_clock(10),
    ));
    rows.push(all_rows(&t.db));
    block_on(run_sync_with(
        &t.db,
        &syncer(&[("acme", Fake::Network), ("beta", Fake::MissingNode)]),
        &FailingDetail,
        &rec,
        hour_clock(11),
    ));
    rows.push(all_rows(&t.db));
    block_on(run_sync_sweeping_with(
        &t.db,
        &ok,
        &NoDetail,
        &SweepPhase::new(FailingSweep),
        &rec,
        hour_clock(12),
    ));
    rows.push(all_rows(&t.db));
    (rec.payloads(), rows)
}

// --- S9 clause 1 (#47): run_sync records and reads sync_state only through the db layer API; no sync_state SQL is left in the app lane ---

/// Gh-like text the db layer's allow-list refuses (spaces, punctuation).
const NOT_A_CODE: &str = "Network: ghp_SECRET_TOKEN_in_stderr";

#[test]
fn s9_c1_47_app_write_is_refused_by_the_db_allow_list() {
    let t = temp_db("c1-47-write", &[]);
    record_sync_state(&t.db, "discovery:acme", "T01", "T02", None).unwrap();
    let before = all_rows(&t.db);
    // The app's one write path hands the text to Db::record_sync_run, which
    // refuses a non-code without writing. Raw SQL would store it and succeed.
    for bad in [NOT_A_CODE, "", "rate limited", "Ünicode"] {
        let err = record_sync_code(&t.db, "discovery:acme", "T03", "T04", Some(bad)).unwrap_err();
        assert!(
            matches!(err, DbError::InvalidSyncErrorCode(_)),
            "{bad:?}: {err:?}"
        );
        assert_eq!(all_rows(&t.db), before, "{bad:?} wrote a row");
    }
    // A new scope is not created either.
    assert!(record_sync_code(&t.db, "discovery:new", "T05", "T06", Some(NOT_A_CODE)).is_err());
    assert!(t.db.sync_state("discovery:new").unwrap().is_none());
}

#[test]
fn s9_c1_47_every_run_code_passes_the_db_allow_list() {
    // Every code a run stores goes through the same allow-list and passes it.
    let t = temp_db("c1-47-codes", &[]);
    for code in [
        SyncErrorCode::GhMissing,
        SyncErrorCode::NotAuthenticated,
        SyncErrorCode::RateLimited,
        SyncErrorCode::Network,
        SyncErrorCode::GraphQl,
        SyncErrorCode::Parse,
        SyncErrorCode::Forbidden,
        SyncErrorCode::MissingNodeId,
        SyncErrorCode::Database,
    ] {
        record_sync_state(&t.db, "sync", "T01", "T02", Some(code)).unwrap();
        let r = t.db.sync_state("sync").unwrap().unwrap();
        assert_eq!(r.last_error.as_deref(), Some(code.as_str()));
    }
}

#[test]
fn s9_c1_47_run_reads_rows_as_the_db_api_returns_them() {
    let t = temp_db("c1-47-read", &[(1, "acme", true)]);
    let rec = Recorder::new(&t.db);
    block_on(run_sync_sweeping_with(
        &t.db,
        &syncer(&[("acme", Fake::Ok(1))]),
        &NoDetail,
        &SweepPhase::new(FailingSweep),
        &rec,
        ticker(),
    ));
    // The app's reader is the db API's row, column for column.
    for r in t.db.sync_states().unwrap() {
        let app = read_sync_state(&t.db, &r.scope).unwrap().unwrap();
        assert_eq!(
            (app.last_started, app.last_success, app.last_error),
            (r.last_started, r.last_success, r.last_error),
            "{}",
            r.scope
        );
    }
    assert!(read_sync_state(&t.db, "missing").unwrap().is_none());
    // The run's sweep decision reads the stored sweep row through the API.
    t.db.record_sync_run(
        SWEEP_RUN_SCOPE,
        "2026-11-19T10:00:00Z",
        "2026-11-19T10:00:05Z",
        None,
    )
    .unwrap();
    let phase = SweepPhase::new(NoSweep);
    assert_eq!(
        phase.last_sweep(&t.db).as_deref(),
        Some("2026-11-19T10:00:00Z")
    );
    assert!(!phase.is_due(&t.db, "2026-11-19T10:05:00Z"));
    assert!(phase.is_due(&t.db, "2026-11-19T10:10:00Z"));
}

// --- S9 clause 2 (#47): stored rows and events for success and failure runs are identical to before the change ---

/// Rows the pre-#47 code (raw-SQL reader, d04ca62) stored after each run
/// of [`success_then_failure_runs`]: scope|started|success|error|cursor|etag.
const BASELINE_ROWS: &[&[&str]] = &[
    &[
        "detail|2026-11-19T10:00:06Z|2026-11-19T10:00:07Z|||",
        "discovery:acme|2026-11-19T10:00:02Z|2026-11-19T10:00:03Z|||",
        "discovery:beta|2026-11-19T10:00:04Z|2026-11-19T10:00:05Z|||",
        "sync|2026-11-19T10:00:01Z|2026-11-19T10:00:09Z|||",
    ],
    &[
        "detail|2026-11-19T11:00:06Z|2026-11-19T10:00:07Z|Database||",
        "discovery:acme|2026-11-19T11:00:02Z|2026-11-19T10:00:03Z|Network||",
        "discovery:beta|2026-11-19T11:00:04Z|2026-11-19T10:00:05Z|MissingNodeId||",
        "sync|2026-11-19T11:00:01Z|2026-11-19T10:00:09Z|Network||",
    ],
    &[
        "detail|2026-11-19T12:00:06Z|2026-11-19T12:00:07Z|||",
        "discovery:acme|2026-11-19T12:00:02Z|2026-11-19T12:00:03Z|||",
        "discovery:beta|2026-11-19T12:00:04Z|2026-11-19T12:00:05Z|||",
        "sweep|2026-11-19T12:00:08Z||Database||",
        "sync|2026-11-19T12:00:01Z|2026-11-19T12:00:10Z|||",
    ],
];

/// Events the pre-#47 code emitted for [`success_then_failure_runs`].
const BASELINE_EVENTS: &str = r#"[
  {
    "done": 1,
    "error": null,
    "failed": 0,
    "org": "acme",
    "phase": "Discovery",
    "prs": 2,
    "total": 2
  },
  {
    "done": 2,
    "error": null,
    "failed": 0,
    "org": "beta",
    "phase": "Discovery",
    "prs": 0,
    "total": 2
  },
  {
    "detail_error": null,
    "detail_prs": 0,
    "error": null,
    "finished_at": "2026-11-19T10:00:09Z",
    "ok": true,
    "orgs": [
      {
        "error": null,
        "ok": true,
        "org": "acme",
        "prs": 2
      },
      {
        "error": null,
        "ok": true,
        "org": "beta",
        "prs": 0
      }
    ],
    "started_at": "2026-11-19T10:00:01Z",
    "sweep_closed": 0,
    "sweep_error": null,
    "sweep_ran": true,
    "sweep_unverifiable": 0
  },
  {
    "done": 1,
    "error": "Network",
    "failed": 1,
    "org": "acme",
    "phase": "Discovery",
    "prs": 0,
    "total": 2
  },
  {
    "done": 2,
    "error": "MissingNodeId",
    "failed": 2,
    "org": "beta",
    "phase": "Discovery",
    "prs": 0,
    "total": 2
  },
  {
    "detail_error": "Database",
    "detail_prs": 0,
    "error": null,
    "finished_at": "2026-11-19T11:00:08Z",
    "ok": false,
    "orgs": [
      {
        "error": "Network",
        "ok": false,
        "org": "acme",
        "prs": 0
      },
      {
        "error": "MissingNodeId",
        "ok": false,
        "org": "beta",
        "prs": 0
      }
    ],
    "started_at": "2026-11-19T11:00:01Z",
    "sweep_closed": 0,
    "sweep_error": null,
    "sweep_ran": false,
    "sweep_unverifiable": 0
  },
  {
    "done": 1,
    "error": null,
    "failed": 0,
    "org": "acme",
    "phase": "Discovery",
    "prs": 2,
    "total": 2
  },
  {
    "done": 2,
    "error": null,
    "failed": 0,
    "org": "beta",
    "phase": "Discovery",
    "prs": 0,
    "total": 2
  },
  {
    "detail_error": null,
    "detail_prs": 0,
    "error": null,
    "finished_at": "2026-11-19T12:00:10Z",
    "ok": true,
    "orgs": [
      {
        "error": null,
        "ok": true,
        "org": "acme",
        "prs": 2
      },
      {
        "error": null,
        "ok": true,
        "org": "beta",
        "prs": 0
      }
    ],
    "started_at": "2026-11-19T12:00:01Z",
    "sweep_closed": 0,
    "sweep_error": "Database",
    "sweep_ran": true,
    "sweep_unverifiable": 0
  }
]"#;

#[test]
fn s9_c2_47_success_and_failure_runs_store_the_same_rows() {
    let (_, rows) = success_then_failure_runs("c2-47-rows");
    assert_eq!(rows, BASELINE_ROWS);
}

#[test]
fn s9_c2_47_success_and_failure_runs_emit_the_same_events() {
    let (events, _) = success_then_failure_runs("c2-47-events");
    let want: Value = serde_json::from_str(BASELINE_EVENTS).unwrap();
    assert_eq!(Value::Array(events), want);
}

// --- S9 clause 3 (#47): an error code the db layer refuses is surfaced as a database failure code, never raw text ---

#[test]
fn s9_c3_47_refused_code_surfaces_as_database_never_text() {
    let t = temp_db("c3-47-code", &[]);
    let written = record_sync_code(&t.db, "sync", "T01", "T02", Some(NOT_A_CODE));
    assert!(matches!(written, Err(DbError::InvalidSyncErrorCode(_))));
    let surfaced = bookkeeping_error(&written);
    assert_eq!(surfaced, Some(SyncErrorCode::Database));
    let json = serde_json::to_string(&surfaced).unwrap();
    assert_eq!(json, "\"Database\"");
    assert!(!json.contains("SECRET"));
    assert!(all_rows(&t.db).iter().all(|r| !r.contains("SECRET")));
    // A write the db layer accepts surfaces nothing.
    assert_eq!(
        bookkeeping_error(&record_sync_code(
            &t.db,
            "sync",
            "T03",
            "T04",
            Some("Network")
        )),
        None
    );
}

#[test]
fn s9_c3_47_run_whose_bookkeeping_is_refused_reports_database() {
    let t = temp_db("c3-47-run", &[(1, "acme", true)]);
    // The db layer refuses the run's own row, with gh-like text in the error.
    t.db.write(|c| {
        c.execute_batch(&format!(
            "CREATE TEMP TRIGGER refuse_run BEFORE INSERT ON main.sync_state
             WHEN NEW.scope = 'sync'
             BEGIN SELECT RAISE(ABORT, '{SECRET}'); END;"
        ))?;
        Ok(())
    })
    .unwrap();
    let rec = Recorder::new(&t.db);
    let done = block_on(run_sync_with(
        &t.db,
        &syncer(&[("acme", Fake::Ok(1))]),
        &NoDetail,
        &rec,
        ticker(),
    ));
    assert!(!done.ok);
    assert_eq!(done.error, Some(SyncErrorCode::Database));
    assert_eq!(rec.names(), ["sync://progress", "sync://done"]);
    let all = serde_json::to_string(&rec.payloads()).unwrap();
    assert!(!all.contains("SECRET"), "{all}");
    assert!(all_rows(&t.db).iter().all(|r| !r.contains("SECRET")));
    assert!(t.db.sync_state(RUN_SCOPE).unwrap().is_none());
}
