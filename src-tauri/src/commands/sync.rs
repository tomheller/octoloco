//! One sync run with events and bookkeeping (S9, S2): for every enabled
//! org, sync it (discovery), emit `sync://progress`, record its `sync_state`
//! row; then, in the same run, sync PR detail for what changed
//! (`sync::detail::sync_details`), record the `detail` `sync_state` row and
//! emit one detail `sync://progress` per batch; then record the run's own
//! `sync_state` row and emit `sync://done`. Failed runs are recorded too.
//! Nothing here logs; payloads and stored errors are typed codes, never raw
//! `gh` stderr or tokens.
//!
//! Both phases are awaited inside one [`run_sync`] call, which is the one
//! body the single-flight scheduler runs, so detail sync never runs as a
//! second concurrent sync. Triggering (refresh command, interval, focus) is
//! wired elsewhere (#27).
//!
//! The closure sweep (S4, #61) is the run's third phase, awaited in the
//! same call after discovery and detail, so it too runs under the
//! scheduler's single-flight guard and never as a second sync:
//!
//! * It runs only when discovery (every org) and detail both succeeded and
//!   the run's bookkeeping did not fail: a failed or rate-limited
//!   discovery or detail pass skips it (a paused scheduler starts no run at
//!   all), and a skipped sweep does not count as a sweep, so the next
//!   successful run sweeps.
//! * It runs about every ten minutes: when at least [`SWEEP_INTERVAL_S`]
//!   seconds have passed since the last sweep started. "Last sweep" is the
//!   later of the in-memory start stamp kept by [`SweepPhase`] (set when a
//!   sweep starts, whatever it finds) and the stored `sync_state` row
//!   [`SWEEP_RUN_SCOPE`]'s `last_started` (written by the sync lane's
//!   `sweep_closures` only when it sent a batch). After a restart the
//!   in-memory stamp is empty, so the stored row decides: a restart within
//!   ten minutes of a sweep that sent a batch does not sweep again; with no
//!   stored row (no sweep ever sent a batch) the first successful run after
//!   a restart sweeps, which makes no gh call unless some PR is absent from
//!   a discovery run it was not yet checked against. A stamp in the future
//!   (the clock went back) makes the sweep due.
//! * A sweep failure never fails the run: `SyncDone.ok`, `SyncDone.error`
//!   and the run's `sync` row ignore it, and discovery and detail data stay
//!   as stored. Its error code goes in `SyncDone.sweep_error`; a failed
//!   batch's code is stored by `sweep_closures` in the `sweep` row (not
//!   written again here), and a failure before any batch (selection read)
//!   is stored here as `Database` in that same row. Codes only, never gh
//!   text.
//! * Events: one `sync://progress` with phase `Sweep` per sweep batch,
//!   after the detail events and before `sync://done`.
//! * A panic inside the sweep (#76) is caught at the sweep future
//!   ([`CatchUnwind`], no extra dependency) and never unwinds through the
//!   run: the in-memory start stamp goes back to what it was before this
//!   sweep (so the next successful run sweeps again), nothing is written to
//!   the `sweep` row here (writing it would store a fresh `last_started`
//!   and so suppress the next sweep just as the stamp would), the panic
//!   payload is dropped unread (its text reaches no table and no event),
//!   and the run goes on to its `sync` row and its one `sync://done` with
//!   `sweep_error` = `Database`, a code only. The run returning normally is
//!   also what releases the scheduler's single-flight flag.
//! * Dropping or aborting the run future while the sweep is in flight
//!   (#80) also puts the in-memory start stamp back, through a drop guard
//!   ([`StampGuard`]) armed when the stamp is set and disarmed only when the
//!   sweep finishes normally, so the next successful run sweeps again. The
//!   scheduler's own drop guard releases the single-flight flag.

use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::pin::Pin;
use std::sync::Mutex;
use std::task::{Context, Poll};

use crate::db::writers::now_iso;
use crate::db::{Db, DbError, DbResult};
use crate::events::{EventSink, OrgSyncResult, SyncDone, SyncErrorCode, SyncPhase, SyncProgress};
use crate::gh::client::GhClient;
use crate::gh::error::GhError;
use crate::sync::detail::{DetailRun, DetailSyncError};
use crate::sync::discovery::{EnabledOrg, OrgSyncError, enabled_orgs};
use crate::sync::sweep::{SWEEP_RUN_SCOPE, SweepRun, batch_error_code};

/// `sync_state.scope` of the whole run.
pub const RUN_SCOPE: &str = "sync";

/// `sync_state.scope` of a run's detail phase. Distinct from the per-PR
/// version scopes `detail:<node id>` the sync lane keeps.
pub const DETAIL_SCOPE: &str = "detail";

/// `sync_state.scope` of one org's discovery.
pub fn org_scope(login: &str) -> String {
    format!("discovery:{login}")
}

impl From<&GhError> for SyncErrorCode {
    fn from(e: &GhError) -> Self {
        match e {
            GhError::GhMissing => Self::GhMissing,
            GhError::NotAuthenticated => Self::NotAuthenticated,
            GhError::RateLimited { .. } => Self::RateLimited,
            GhError::Network(_) => Self::Network,
            GhError::GraphQl(_) => Self::GraphQl,
            GhError::Parse(_) => Self::Parse,
            GhError::Forbidden(_) => Self::Forbidden,
        }
    }
}

impl From<&OrgSyncError> for SyncErrorCode {
    fn from(e: &OrgSyncError) -> Self {
        match e {
            OrgSyncError::Gh(g) => Self::from(g),
            OrgSyncError::Db(_) => Self::Database,
            OrgSyncError::MissingNodeId { .. } => Self::MissingNodeId,
        }
    }
}

impl From<&DetailSyncError> for SyncErrorCode {
    fn from(e: &DetailSyncError) -> Self {
        match e {
            DetailSyncError::Gh(g) => Self::from(g),
            DetailSyncError::Db(_) => Self::Database,
        }
    }
}

/// Syncs one org and returns how many PRs were stored. Injected so tests
/// need neither gh nor network.
pub trait OrgSyncer {
    fn sync_org(
        &self,
        db: &Db,
        org: &EnabledOrg,
    ) -> impl Future<Output = Result<usize, OrgSyncError>>;
}

/// The real syncer: the sync lane's discovery for one org over a gh client.
/// It is exactly [`crate::sync::discovery::sync_org`]; the app lane keeps no
/// copy of its steps.
pub struct GhOrgSyncer<C: GhClient>(pub C);

impl<C: GhClient> OrgSyncer for GhOrgSyncer<C> {
    async fn sync_org(&self, db: &Db, org: &EnabledOrg) -> Result<usize, OrgSyncError> {
        crate::sync::discovery::sync_org(&self.0, db, org).await
    }
}

/// Syncs PR detail for the stored PRs that changed since their detail was
/// last stored. Injected so tests need neither gh nor network. `now` is the
/// `YYYY-MM-DDTHH:MM:SSZ` time stamped on stored rows.
pub trait DetailSyncer {
    fn sync_details(&self, db: &Db, now: &str) -> impl Future<Output = Result<DetailRun, DbError>>;
}

/// The real detail syncer: exactly the sync lane's
/// [`crate::sync::detail::sync_details`] over a gh client, with no opened
/// PRs (opening a PR is wired by a later item) and the inbox lane's
/// [`crate::inbox::recompute_hook`]: each batch's `pr_derived` rows are
/// recomputed inside the batch's own transaction, so a failing recompute
/// rolls the whole batch back.
pub struct GhDetailSyncer<C: GhClient>(pub C);

impl<C: GhClient> DetailSyncer for GhDetailSyncer<C> {
    async fn sync_details(&self, db: &Db, now: &str) -> Result<DetailRun, DbError> {
        crate::sync::detail::sync_details(&self.0, db, &[], now, crate::inbox::recompute_hook).await
    }
}

/// Runs one closure sweep (S4). Injected so tests need neither gh nor
/// network. `now` is the `YYYY-MM-DDTHH:MM:SSZ` time stamped on stored rows.
pub trait SweepSyncer {
    fn sweep(&self, db: &Db, now: &str) -> impl Future<Output = Result<SweepRun, DbError>>;
}

/// The real sweep: exactly the sync lane's
/// [`crate::sync::sweep::sweep_closures`] over a gh client (only the
/// read-only by-id closure query), with the inbox lane's
/// [`crate::inbox::recompute_hook`] recomputing `pr_derived` inside each
/// batch's transaction.
pub struct GhSweepSyncer<C: GhClient>(pub C);

impl<C: GhClient> SweepSyncer for GhSweepSyncer<C> {
    async fn sweep(&self, db: &Db, now: &str) -> Result<SweepRun, DbError> {
        crate::sync::sweep::sweep_closures(&self.0, db, now, crate::inbox::recompute_hook).await
    }
}

/// Never sweeps; the sweep type of [`run_sync_with`], which runs discovery
/// and detail only.
pub struct NoSweep;

impl SweepSyncer for NoSweep {
    async fn sweep(&self, _db: &Db, _now: &str) -> Result<SweepRun, DbError> {
        Ok(SweepRun::default())
    }
}

/// Default seconds between closure sweeps: about every ten minutes. The
/// `sweep_interval_s` setting overrides it.
pub const SWEEP_INTERVAL_S: i64 = 600;
/// Shortest sweep gap honoured, whatever the setting says.
pub const MIN_SWEEP_INTERVAL_S: i64 = 60;

/// Days since 1970-01-01 of a civil date (Howard Hinnant).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Epoch seconds of a `YYYY-MM-DDTHH:MM:SSZ` stamp; `None` for anything
/// else.
pub fn iso_to_epoch(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() != 20
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[19] != b'Z'
    {
        return None;
    }
    let n = |r: std::ops::Range<usize>| -> Option<i64> {
        let t = s.get(r)?;
        t.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| t.parse().ok())?
    };
    let (y, mo, d) = (n(0..4)?, n(5..7)?, n(8..10)?);
    let (h, mi, se) = (n(11..13)?, n(14..16)?, n(17..19)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || se > 60 {
        return None;
    }
    Some(days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + se)
}

/// Whether a sweep is due at `now` given the last sweep's start: due when
/// there was none, when [`SWEEP_INTERVAL_S`] seconds have passed, or when
/// the last start lies in the future (the clock went back). An unreadable
/// `now` is never due (no sweep on a broken clock).
pub fn sweep_due(last: Option<&str>, now: &str) -> bool {
    sweep_due_after(last, now, SWEEP_INTERVAL_S)
}

/// [`sweep_due`] with the gap from the `sweep_interval_s` setting (never
/// shorter than [`MIN_SWEEP_INTERVAL_S`]).
pub fn sweep_due_after(last: Option<&str>, now: &str, interval_s: i64) -> bool {
    let interval_s = interval_s.max(MIN_SWEEP_INTERVAL_S);
    let Some(now) = iso_to_epoch(now) else {
        return false;
    };
    match last.and_then(iso_to_epoch) {
        None => true,
        Some(last) => now < last || now - last >= interval_s,
    }
}

/// The run's sweep phase: a [`SweepSyncer`] plus the in-memory start stamp
/// of the last sweep this process ran (see the module docs for how it and
/// the stored [`SWEEP_RUN_SCOPE`] row decide when a sweep is due).
pub struct SweepPhase<W: SweepSyncer> {
    pub syncer: W,
    last_started: Mutex<Option<String>>,
}

impl<W: SweepSyncer> SweepPhase<W> {
    /// A phase that has not swept in this process yet.
    pub fn new(syncer: W) -> Self {
        Self {
            syncer,
            last_started: Mutex::new(None),
        }
    }

    /// When this process last started a sweep, if it did.
    pub fn last_started(&self) -> Option<String> {
        self.last_started
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// The later of the in-memory stamp and the stored `sweep` row's
    /// `last_started` (an unreadable row counts as none).
    pub fn last_sweep(&self, db: &Db) -> Option<String> {
        let stored = read_sync_state(db, SWEEP_RUN_SCOPE)
            .ok()
            .flatten()
            .and_then(|r| r.last_started)
            .filter(|s| iso_to_epoch(s).is_some());
        let memory = self.last_started().filter(|s| iso_to_epoch(s).is_some());
        match (stored, memory) {
            (Some(a), Some(b)) => Some(if iso_to_epoch(&a) >= iso_to_epoch(&b) {
                a
            } else {
                b
            }),
            (a, b) => a.or(b),
        }
    }

    /// Whether a sweep is due at `now`.
    pub fn is_due(&self, db: &Db, now: &str) -> bool {
        let secs = db
            .read(crate::settings::load)
            .map_or(SWEEP_INTERVAL_S, |s| i64::from(s.sweep_interval_s));
        sweep_due_after(self.last_sweep(db).as_deref(), now, secs)
    }

    /// Stamps the start of a sweep; returns the stamp it replaced.
    fn mark_started(&self, now: &str) -> Option<String> {
        self.last_started
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replace(now.to_owned())
    }

    /// Puts back the stamp [`Self::mark_started`] replaced (after a panic
    /// or a cancelled sweep).
    fn restore_started(&self, previous: Option<String>) {
        *self.last_started.lock().unwrap_or_else(|e| e.into_inner()) = previous;
    }
}

/// Puts the phase's previous start stamp back when dropped while armed: a
/// sweep that panics, or whose run future is dropped or aborted mid-sweep,
/// leaves no stamp of its own. [`Self::keep`] disarms it once the sweep
/// finished normally, so that sweep's new stamp stays.
struct StampGuard<'a, W: SweepSyncer> {
    phase: &'a SweepPhase<W>,
    previous: Option<Option<String>>,
}

impl<'a, W: SweepSyncer> StampGuard<'a, W> {
    /// Stamps the start of a sweep at `now` and arms the guard with the
    /// stamp it replaced.
    fn stamp(phase: &'a SweepPhase<W>, now: &str) -> Self {
        let previous = phase.mark_started(now);
        Self {
            phase,
            previous: Some(previous),
        }
    }

    /// The sweep finished normally: its new stamp stays.
    fn keep(mut self) {
        self.previous = None;
    }
}

impl<W: SweepSyncer> Drop for StampGuard<'_, W> {
    fn drop(&mut self) {
        if let Some(previous) = self.previous.take() {
            self.phase.restore_started(previous);
        }
    }
}

/// Polls a future inside [`std::panic::catch_unwind`]: a panic while
/// polling ends the future with `Err(payload)` instead of unwinding into the
/// caller. The inner future is boxed so no unsafe pin projection is needed,
/// and it is never polled again after a panic. Unwind safety is asserted:
/// after a panic the sweep's own state is discarded, the phase's stamp lives
/// behind a poison-tolerant mutex and is reset by the caller, and the db
/// reports a poisoned writer as a typed error rather than panicking.
struct CatchUnwind<F: Future>(Pin<Box<F>>);

impl<F: Future> Future for CatchUnwind<F> {
    type Output = std::thread::Result<F::Output>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let inner = self.get_mut().0.as_mut();
        match std::panic::catch_unwind(AssertUnwindSafe(|| inner.poll(cx))) {
            Ok(Poll::Pending) => Poll::Pending,
            Ok(Poll::Ready(v)) => Poll::Ready(Ok(v)),
            Err(payload) => Poll::Ready(Err(payload)),
        }
    }
}

/// Upserts one `sync_state` row through the db lane's allow-listed
/// [`Db::record_sync_run`]: only the typed code's text is ever stored.
/// `last_started` is always set; on success `last_success` is set and
/// `last_error` cleared; on failure `last_error` is the code and the
/// previous `last_success` is kept.
pub fn record_sync_state(
    db: &Db,
    scope: &str,
    started: &str,
    finished: &str,
    error: Option<SyncErrorCode>,
) -> DbResult<()> {
    record_sync_code(
        db,
        scope,
        started,
        finished,
        error.map(SyncErrorCode::as_str),
    )
}

/// The app's one `sync_state` write: hands `code` (the stored error text)
/// to [`Db::record_sync_run`], whose allow-list refuses anything that is
/// not a short code without writing. No `sync_state` SQL lives in the app.
pub(crate) fn record_sync_code(
    db: &Db,
    scope: &str,
    started: &str,
    finished: &str,
    code: Option<&str>,
) -> DbResult<()> {
    db.record_sync_run(scope, started, finished, code)
}

/// The failure code a bookkeeping write surfaces to the run: any refusal
/// (a database error, or an error code the db layer's allow-list refuses)
/// is [`SyncErrorCode::Database`], never the db error's text.
fn bookkeeping_error(written: &DbResult<()>) -> Option<SyncErrorCode> {
    written.as_ref().err().map(|_| SyncErrorCode::Database)
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// What the detail phase did, for `sync://done`.
struct DetailOutcome {
    prs: u32,
    error: Option<SyncErrorCode>,
}

/// The detail phase: runs `detail` once, records the [`DETAIL_SCOPE`]
/// `sync_state` row (an error code only), then emits one detail
/// `sync://progress` per batch. A failure here never touches what
/// discovery stored. Returns the phase outcome and whether bookkeeping
/// failed.
async fn run_detail_phase<D, E, N>(db: &Db, detail: &D, sink: &E, now: &N) -> (DetailOutcome, bool)
where
    D: DetailSyncer,
    E: EventSink,
    N: Fn() -> String,
{
    let started = now();
    let run = detail.sync_details(db, &started).await;
    let error = match &run {
        Err(_) => Some(SyncErrorCode::Database),
        Ok(r) => r
            .batches
            .iter()
            .find_map(|b| b.result.as_ref().err().map(SyncErrorCode::from)),
    };
    let bookkeeping_failed = bookkeeping_error(&record_sync_state(
        db,
        DETAIL_SCOPE,
        &started,
        &now(),
        error,
    ))
    .is_some();
    let mut prs = 0;
    if let Ok(r) = &run {
        let total = count(r.batches.len());
        let mut failed = 0;
        for (i, b) in r.batches.iter().enumerate() {
            let (stored, err) = match &b.result {
                Ok(n) => (count(*n), None),
                Err(e) => (0, Some(SyncErrorCode::from(e))),
            };
            if err.is_some() {
                failed += 1;
            }
            prs += stored;
            sink.emit(&SyncProgress {
                phase: SyncPhase::Detail,
                org: String::new(),
                done: count(i + 1),
                total,
                prs: stored,
                failed,
                error: err,
            });
        }
    }
    (DetailOutcome { prs, error }, bookkeeping_failed)
}

/// What the sweep phase did, for `sync://done`.
#[derive(Default)]
struct SweepOutcome {
    ran: bool,
    closed: u32,
    unverifiable: u32,
    error: Option<SyncErrorCode>,
}

/// The sweep phase: when due, stamps its start, runs the sweep once and
/// emits one sweep `sync://progress` per batch. A batch failure's code is
/// already stored by the sweep itself; a failure before any batch is
/// stored here as `Database`, so one failed sweep writes its code once. A
/// panic in the sweep is caught: the stamp is reset, nothing is stored,
/// and the outcome carries `Database` (see the module docs). If the run
/// future is dropped mid-sweep the stamp is reset too ([`StampGuard`]).
/// Never touches discovery or detail data.
async fn run_sweep_phase<W, E, N>(db: &Db, phase: &SweepPhase<W>, sink: &E, now: &N) -> SweepOutcome
where
    W: SweepSyncer,
    E: EventSink,
    N: Fn() -> String,
{
    let started = now();
    if !phase.is_due(db, &started) {
        return SweepOutcome::default();
    }
    let stamp = StampGuard::stamp(phase, &started);
    let mut out = SweepOutcome {
        ran: true,
        ..SweepOutcome::default()
    };
    let swept = CatchUnwind(Box::pin(phase.syncer.sweep(db, &started))).await;
    let Ok(swept) = swept else {
        // Panicked: the payload is dropped unread (no text is kept), the
        // stamp goes back so the next successful run sweeps, and no row is
        // written (a stored `last_started` would suppress that sweep too).
        drop(stamp);
        out.error = Some(SyncErrorCode::Database);
        return out;
    };
    stamp.keep();
    match swept {
        Err(_) => {
            out.error = Some(SyncErrorCode::Database);
            let _ = record_sync_state(db, SWEEP_RUN_SCOPE, &started, &now(), out.error);
        }
        Ok(run) => {
            let total = count(run.batches.len());
            let mut failed = 0;
            for (i, b) in run.batches.iter().enumerate() {
                let (closed, err) = match &b.result {
                    Ok(s) => (count(s.merged + s.closed), None),
                    Err(e) => (0, Some(batch_error_code(e))),
                };
                if err.is_some() {
                    failed += 1;
                    out.error = out.error.or(err);
                }
                sink.emit(&SyncProgress {
                    phase: SyncPhase::Sweep,
                    org: String::new(),
                    done: count(i + 1),
                    total,
                    prs: closed,
                    failed,
                    error: err,
                });
            }
            let s = run.swept();
            out.closed = count(s.merged + s.closed);
            out.unverifiable = count(s.unverifiable);
        }
    }
    out
}

/// Runs one sync with timestamps from `now`: discovery over every enabled
/// org, then the detail phase, both inside this one call; no sweep. Emits
/// one discovery `sync://progress` per org, one detail `sync://progress`
/// per detail batch, then exactly one `sync://done`, after `sync_state` is
/// written. Returns the `sync://done` payload.
pub async fn run_sync_with<S, D, E, N>(
    db: &Db,
    syncer: &S,
    detail: &D,
    sink: &E,
    now: N,
) -> SyncDone
where
    S: OrgSyncer,
    D: DetailSyncer,
    E: EventSink,
    N: Fn() -> String,
{
    run_sync_phases(db, syncer, detail, None::<&SweepPhase<NoSweep>>, sink, now).await
}

/// [`run_sync_with`] plus the closure sweep as the run's third phase, in
/// this same call: after a discovery and detail pass that both succeeded,
/// when due (see the module docs). Emits the sweep's `sync://progress`
/// events after the detail ones and before the one `sync://done`.
pub async fn run_sync_sweeping_with<S, D, W, E, N>(
    db: &Db,
    syncer: &S,
    detail: &D,
    sweep: &SweepPhase<W>,
    sink: &E,
    now: N,
) -> SyncDone
where
    S: OrgSyncer,
    D: DetailSyncer,
    W: SweepSyncer,
    E: EventSink,
    N: Fn() -> String,
{
    run_sync_phases(db, syncer, detail, Some(sweep), sink, now).await
}

async fn run_sync_phases<S, D, W, E, N>(
    db: &Db,
    syncer: &S,
    detail: &D,
    sweep: Option<&SweepPhase<W>>,
    sink: &E,
    now: N,
) -> SyncDone
where
    S: OrgSyncer,
    D: DetailSyncer,
    W: SweepSyncer,
    E: EventSink,
    N: Fn() -> String,
{
    let started_at = now();
    let mut results = Vec::new();
    let mut run_error = None;

    match enabled_orgs(db) {
        Err(_) => run_error = Some(SyncErrorCode::Database),
        Ok(orgs) => {
            let total = count(orgs.len());
            let mut failed = 0;
            for (i, org) in orgs.iter().enumerate() {
                let org_started = now();
                let (prs, error) = match syncer.sync_org(db, org).await {
                    Ok(n) => (count(n), None),
                    Err(e) => (0, Some(SyncErrorCode::from(&e))),
                };
                if error.is_some() {
                    failed += 1;
                }
                let written =
                    record_sync_state(db, &org_scope(&org.login), &org_started, &now(), error);
                if let Some(code) = bookkeeping_error(&written) {
                    run_error = Some(code);
                }
                sink.emit(&SyncProgress {
                    phase: SyncPhase::Discovery,
                    org: org.login.clone(),
                    done: count(i + 1),
                    total,
                    prs,
                    failed,
                    error,
                });
                results.push(OrgSyncResult {
                    org: org.login.clone(),
                    ok: error.is_none(),
                    prs,
                    error,
                });
            }
        }
    }

    // Detail runs after discovery, awaited in this same run (never spawned),
    // so the scheduler's single-flight guard covers both phases.
    let (detail_out, detail_bookkeeping_failed) = run_detail_phase(db, detail, sink, &now).await;
    if detail_bookkeeping_failed {
        run_error = Some(SyncErrorCode::Database);
    }

    let first_org_error = results.iter().find_map(|r| r.error);
    // The sweep is the third phase of this same run (awaited, never
    // spawned), only after a fully successful discovery and detail pass.
    let sweep_out = match sweep {
        Some(phase)
            if run_error.is_none() && first_org_error.is_none() && detail_out.error.is_none() =>
        {
            run_sweep_phase(db, phase, sink, &now).await
        }
        _ => SweepOutcome::default(),
    };

    let finished_at = now();
    let stored_error = run_error.or(first_org_error).or(detail_out.error);
    let written = record_sync_state(db, RUN_SCOPE, &started_at, &finished_at, stored_error);
    if let Some(code) = bookkeeping_error(&written) {
        run_error = Some(code);
    }
    let done = SyncDone {
        ok: run_error.is_none() && first_org_error.is_none() && detail_out.error.is_none(),
        started_at,
        finished_at,
        error: run_error,
        orgs: results,
        detail_prs: detail_out.prs,
        detail_error: detail_out.error,
        sweep_ran: sweep_out.ran,
        sweep_closed: sweep_out.closed,
        sweep_unverifiable: sweep_out.unverifiable,
        sweep_error: sweep_out.error,
    };
    sink.emit(&done);
    done
}

/// [`run_sync_sweeping_with`] on the wall clock: discovery, detail, then
/// the closure sweep when due, all in this one call.
pub async fn run_sync<S: OrgSyncer, D: DetailSyncer, W: SweepSyncer, E: EventSink>(
    db: &Db,
    syncer: &S,
    detail: &D,
    sweep: &SweepPhase<W>,
    sink: &E,
) -> SyncDone {
    run_sync_sweeping_with(db, syncer, detail, sweep, sink, now_iso).await
}

/// The bookkeeping columns of one `sync_state` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncStateRow {
    pub last_started: Option<String>,
    pub last_success: Option<String>,
    pub last_error: Option<String>,
}

impl From<crate::db::sync_state::SyncStateRow> for SyncStateRow {
    fn from(r: crate::db::sync_state::SyncStateRow) -> Self {
        Self {
            last_started: r.last_started,
            last_success: r.last_success,
            last_error: r.last_error,
        }
    }
}

/// Reads one `sync_state` row, if the scope has one, through the db
/// layer's [`Db::sync_state`].
pub fn read_sync_state(db: &Db, scope: &str) -> DbResult<Option<SyncStateRow>> {
    Ok(db.sync_state(scope)?.map(SyncStateRow::from))
}

/// Test double: a detail phase with nothing to fetch (no batches).
#[cfg(test)]
pub(crate) struct NoDetail;

#[cfg(test)]
impl DetailSyncer for NoDetail {
    async fn sync_details(&self, _db: &Db, _now: &str) -> Result<DetailRun, DbError> {
        Ok(DetailRun::default())
    }
}

#[cfg(test)]
#[path = "sync_tests.rs"]
mod sync_tests;

#[cfg(test)]
#[path = "sync_org_call_tests.rs"]
mod sync_org_call_tests;

#[cfg(test)]
#[path = "sync_detail_tests.rs"]
mod sync_detail_tests;

#[cfg(test)]
#[path = "sync_sweep_tests.rs"]
mod sync_sweep_tests;
