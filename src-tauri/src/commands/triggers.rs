//! Sync triggers (S8): the `refresh` command, the window-focus handler and
//! the settings-interval driver. Every trigger goes through the sync lane's
//! single-flight [`Scheduler`], so overlapping syncs are impossible.
//!
//! The scheduler, clock, sleeper and spawner are injected: tests drive all
//! of it with fakes, never real sleeps, windows or gh.

use crate::commands::routing::ClientSource;
use crate::gh::check::{RateSample, parse_rate_limits};
use crate::gh::client::GhClient;
use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::sync::Arc;
use std::task::Poll;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::commands::routing::{Routed, SystemClients};
use crate::commands::sync::{SweepPhase, run_sync};
use crate::db::Db;
use crate::events::TauriSink;
use crate::settings::{self, Settings};
use crate::sync::scheduler::{
    Clock, Refused, Scheduler, SnoozeWaker, SyncRunner, SystemClock, Trigger,
};

/// What a trigger did. Being refused is an outcome, not an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum TriggerOutcome {
    /// A sync started; it finishes in the background and reports through
    /// `sync://progress` and `sync://done`.
    Started,
    /// A sync was already running; nothing new started.
    AlreadyRunning,
    /// Rate limits are nearly exhausted; syncing is paused.
    Paused,
    /// An interval tick came before the interval elapsed.
    NotDue,
    /// The sync service is not set up (the app failed to open its database).
    Unavailable,
}

impl From<Refused> for TriggerOutcome {
    fn from(r: Refused) -> Self {
        match r {
            Refused::AlreadyRunning => Self::AlreadyRunning,
            Refused::Paused => Self::Paused,
            Refused::NotDue => Self::NotDue,
        }
    }
}

/// A sync future handed to the runtime to finish in the background.
pub type BoxedSync = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

/// Fires `t` on the scheduler and returns as soon as it is known whether a
/// sync started: the trigger is polled once (a refusal is decided before the
/// sync's first await) and, if the sync is under way, the rest of it is
/// handed to `spawn`.
pub async fn start<C, R, F>(sched: Arc<Scheduler<C, R>>, t: Trigger, spawn: F) -> TriggerOutcome
where
    C: Clock + 'static,
    R: SyncRunner + 'static,
    F: FnOnce(BoxedSync),
{
    let mut fut = Box::pin(async move { sched.trigger(t).await.map(|_| ()) });
    match poll_fn(|cx| Poll::Ready(fut.as_mut().poll(cx))).await {
        Poll::Ready(Ok(())) => TriggerOutcome::Started,
        Poll::Ready(Err(r)) => r.into(),
        Poll::Pending => {
            spawn(Box::pin(async move {
                let _ = fut.await;
            }));
            TriggerOutcome::Started
        }
    }
}

/// The pure focus decision: a window gaining focus asks for a sync; every
/// other window event (including losing focus) does not.
pub fn trigger_for_window_event(e: &tauri::WindowEvent) -> Option<Trigger> {
    match e {
        tauri::WindowEvent::Focused(true) => Some(Trigger::Focus),
        _ => None,
    }
}

/// The focus handler: for a focus-gained event, the future that fires the
/// `Focus` trigger (to be spawned by the caller); otherwise `None`.
pub fn on_window_event<C, R, F>(
    sched: &Arc<Scheduler<C, R>>,
    e: &tauri::WindowEvent,
    spawn: F,
) -> Option<impl Future<Output = TriggerOutcome> + Send + 'static>
where
    C: Clock + 'static,
    R: SyncRunner + 'static,
    F: FnOnce(BoxedSync) + Send + 'static,
{
    let t = trigger_for_window_event(e)?;
    let sched = Arc::clone(sched);
    Some(async move { start(sched, t, spawn).await })
}

/// Shortest interval honoured, whatever the setting says.
pub const MIN_INTERVAL: Duration = Duration::from_secs(10);
/// Longest the driver sleeps before re-reading the setting, so a changed
/// interval takes effect within this long, without a restart.
pub const MAX_TICK: Duration = Duration::from_secs(15);
/// Shortest driver sleep, so a running sync never makes it spin.
pub const MIN_TICK: Duration = Duration::from_secs(1);

/// The scheduler interval for a `sync_interval_s` value.
pub fn interval_from_setting(secs: u32) -> Duration {
    Duration::from_secs(u64::from(secs)).max(MIN_INTERVAL)
}

/// Reads `sync_interval_s` from the settings table; defaults when unreadable.
pub fn read_interval(db: &Db) -> Duration {
    let secs = db
        .read(settings::load)
        .map_or(Settings::default().sync_interval_s, |s| s.sync_interval_s);
    interval_from_setting(secs)
}

/// Sleeps for the driver. Returns `false` to stop the driver (tests).
pub trait Sleeper: Send + Sync {
    fn sleep(&self, d: Duration) -> impl Future<Output = bool> + Send;
}

/// Real sleeper on the async runtime.
pub struct TokioSleeper;

impl Sleeper for TokioSleeper {
    async fn sleep(&self, d: Duration) -> bool {
        tokio::time::sleep(d).await;
        true
    }
}

/// One driver tick: re-reads the interval setting into the scheduler and,
/// when due, fires the `Interval` trigger (refused if a sync runs). Returns
/// what the trigger did (`None` when not due) and how long to sleep.
pub async fn interval_tick<C, R, I, F>(
    sched: &Arc<Scheduler<C, R>>,
    clock: &dyn Clock,
    read: &I,
    spawn: F,
) -> (Option<TriggerOutcome>, Duration)
where
    C: Clock + 'static,
    R: SyncRunner + 'static,
    I: Fn() -> Duration,
    F: FnOnce(BoxedSync),
{
    // Every tick wakes expired snoozes (I12) first, whether or not a sync
    // is due, running or paused. A failed wake is logged by the scheduler
    // and never stops the driver.
    let _ = sched.tick();
    sched.set_base_interval(read());
    let fired = if sched.next_due().is_some_and(|due| due <= clock.now()) {
        Some(start(Arc::clone(sched), Trigger::Interval, spawn).await)
    } else {
        None
    };
    let wait = match sched.next_due() {
        Some(due) => due.saturating_sub(clock.now()).clamp(MIN_TICK, MAX_TICK),
        None => MAX_TICK,
    };
    (fired, wait)
}

/// The interval driver: ticks until the sleeper says stop, re-reading the
/// `sync_interval_s` setting on every tick.
pub async fn run_interval<C, R, I, S, F>(
    sched: Arc<Scheduler<C, R>>,
    clock: Arc<dyn Clock>,
    read: I,
    sleeper: S,
    spawn: F,
) where
    C: Clock + 'static,
    R: SyncRunner + 'static,
    I: Fn() -> Duration,
    S: Sleeper,
    F: Fn(BoxedSync),
{
    loop {
        let (_, wait) = interval_tick(&sched, clock.as_ref(), &read, &spawn).await;
        if !sleeper.sleep(wait).await {
            break;
        }
    }
}

/// A clock shared between the scheduler and the interval driver.
#[derive(Clone)]
pub struct SharedClock(pub Arc<dyn Clock>);

impl Clock for SharedClock {
    fn now(&self) -> Duration {
        self.0.now()
    }
}

impl SharedClock {
    pub fn system() -> Self {
        Self(Arc::new(SystemClock::new()))
    }
}

/// The app's sync runner: one [`run_sync`] (discovery, then detail, then
/// the closure sweep when due, all in the same run) over the real gh
/// client, emitting through Tauri. Concrete (no generic client) so its
/// future is provably `Send`.
pub struct AppSyncRunner {
    pub db: Arc<Db>,
    pub syncer: Routed<SystemClients>,
    pub detail: Routed<SystemClients>,
    pub sweep: SweepPhase<Routed<SystemClients>>,
    /// Per-org clocks of the repo catalog refresh that follows a run.
    pub catalog: Arc<crate::commands::repo_catalog::CatalogState>,
    /// Throttles the per-account team refresh that precedes a run.
    pub teams: crate::commands::teams::TeamsClock,
    /// The rate limits read after the last run.
    pub rates: std::sync::Mutex<Vec<RateSample>>,
    /// Emits through Tauri; refreshes the tray after `sync://done`.
    pub sink: crate::commands::tray::TrayRefreshSink<
        crate::commands::notify_sound::SoundSink<
            crate::commands::notify::NotifySink<TauriSink<tauri::Wry>>,
        >,
    >,
}

impl SyncRunner for AppSyncRunner {
    type Error = std::convert::Infallible;

    // The trait requires this future to be `Send`; the compiler checks it
    // here and `app_sync_runner_future_is_send` checks it again.
    async fn run(&self) -> Result<(), Self::Error> {
        // Team review requests only count once my teams are known: read them
        // first, per account, so this run's reasons already use them.
        if self.teams.due() {
            crate::commands::teams::refresh_teams_routed(
                &crate::commands::routing::SystemClients,
                &self.db,
            )
            .await;
        }
        run_sync(
            &self.db,
            &self.syncer,
            &self.detail,
            &self.sweep,
            &self.sink,
        )
        .await;
        // Every repo of every org, for the Repos view; best effort, after the run.
        crate::commands::repo_catalog::refresh_catalog(
            &SystemClients,
            &self.db,
            &self.catalog,
            false,
            &self.sink,
        )
        .await;
        let samples = rate_samples(&SystemClients, &self.db).await;
        *self.rates.lock().unwrap_or_else(|e| e.into_inner()) = samples;
        Ok(())
    }

    fn rate_samples(&self) -> Vec<RateSample> {
        self.rates.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

/// Every syncing account's GraphQL and core limits; asking costs no quota.
/// One that cannot be read is left out.
async fn rate_samples<S: ClientSource>(src: &S, db: &Db) -> Vec<RateSample> {
    let mut clients = vec![src.primary()];
    for a in db.list_accounts().unwrap_or_default() {
        if a.enabled
            && let Ok(c) = src.for_account(&a.login).await
        {
            clients.push(c);
        }
    }
    let mut out = Vec::new();
    for c in clients {
        if let Ok(v) = c.rate_limit().await
            && let Ok(samples) = parse_rate_limits(&v)
        {
            // REST search has its own tiny limit and is never used.
            out.extend(samples.into_iter().filter(|s| s.resource != "search"));
        }
    }
    out
}

/// Builds a scheduler with the system-clock snooze waker on `db` attached,
/// so every [`interval_tick`] wakes expired snoozes (I12). The app builds
/// its scheduler here.
pub fn new_app_scheduler<C: Clock, R: SyncRunner>(
    clock: C,
    runner: R,
    interval: Duration,
    db: &Arc<Db>,
) -> Scheduler<C, R> {
    Scheduler::new(clock, runner, interval).with_snooze_waker(SnoozeWaker::system(Arc::clone(db)))
}

/// The scheduler the app manages as state.
pub type AppScheduler = Scheduler<SharedClock, AppSyncRunner>;

fn spawn_on_runtime(f: BoxedSync) {
    tauri::async_runtime::spawn(f);
}

/// Spawn function for the app's async runtime.
pub fn app_spawner() -> fn(BoxedSync) {
    spawn_on_runtime
}

/// The body of `refresh`: fires the `Manual` trigger on the managed
/// scheduler, or reports `Unavailable` when there is none.
pub async fn refresh_with<C, R, F>(sched: Option<Arc<Scheduler<C, R>>>, spawn: F) -> TriggerOutcome
where
    C: Clock + 'static,
    R: SyncRunner + 'static,
    F: FnOnce(BoxedSync),
{
    match sched {
        Some(s) => start(s, Trigger::Manual, spawn).await,
        None => TriggerOutcome::Unavailable,
    }
}

/// Starts one sync now (manual refresh). Refused, not queued, while one
/// runs.
#[tauri::command]
#[specta::specta]
pub async fn refresh(app: tauri::AppHandle) -> TriggerOutcome {
    use tauri::Manager;
    let sched = app.try_state::<Arc<AppScheduler>>().map(|s| Arc::clone(&s));
    refresh_with(sched, app_spawner()).await
}

#[cfg(test)]
#[path = "triggers_tests.rs"]
mod triggers_tests;
