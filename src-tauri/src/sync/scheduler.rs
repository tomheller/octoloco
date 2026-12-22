//! Sync scheduler (S8, S10): single-flight starts from interval, focus and
//! manual triggers, with back-off from rate-limit samples. The clock and the
//! sync itself are injected, so tests never sleep and never call gh.
//!
//! Every driver tick also wakes expired snoozes (I12) through
//! [`Scheduler::tick`], whether or not a sync runs that tick.

use crate::db::{Db, DbError, DbResult};
use crate::gh::check::RateSample;
use crate::inbox::reminders::due_waiting_reminders;
use crate::inbox::{InboxItem, wake_expired_snoozes};
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::time::{SystemTime, UNIX_EPOCH};

/// What asked for a sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    /// The settings-interval timer fired; starts only when the (backed-off)
    /// interval has elapsed since the last start.
    Interval,
    /// The window gained focus.
    Focus,
    /// The user pressed refresh.
    Manual,
}

/// Why a trigger did not start a sync. Refused triggers are dropped, never
/// queued.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// A sync is already running.
    AlreadyRunning,
    /// Rate limit remaining is under 5%.
    Paused,
    /// An interval tick arrived before the interval elapsed.
    NotDue,
}

/// Back-off level derived from rate-limit samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backoff {
    /// Remaining is at least 20% (or there is no usable data).
    Normal,
    /// Remaining is under 20%: the interval doubles.
    Doubled,
    /// Remaining is under 5%: syncing pauses.
    Paused,
}

/// Back-off for one sample. Integer maths only; a zero limit means "no
/// data" and yields `Normal` rather than dividing by zero.
pub fn backoff_for(remaining: u32, limit: u32) -> Backoff {
    if limit == 0 {
        return Backoff::Normal;
    }
    let r = u64::from(remaining) * 100;
    let l = u64::from(limit);
    if r < l * 5 {
        Backoff::Paused
    } else if r < l * 20 {
        Backoff::Doubled
    } else {
        Backoff::Normal
    }
}

/// The most severe back-off across all samples; no samples means `Normal`.
pub fn backoff_from(samples: &[RateSample]) -> Backoff {
    samples
        .iter()
        .map(|s| backoff_for(s.remaining, s.limit))
        .max_by_key(|b| match b {
            Backoff::Normal => 0,
            Backoff::Doubled => 1,
            Backoff::Paused => 2,
        })
        .unwrap_or(Backoff::Normal)
}

/// The interval to wait under `b`; `None` when paused.
pub fn effective_interval(base: Duration, b: Backoff) -> Option<Duration> {
    match b {
        Backoff::Normal => Some(base),
        Backoff::Doubled => Some(base.saturating_mul(2)),
        Backoff::Paused => None,
    }
}

/// Monotonic time source, injected so tests control it.
pub trait Clock: Send + Sync {
    fn now(&self) -> Duration;
}

/// Real clock: time since the scheduler's clock was created.
pub struct SystemClock(Instant);

impl SystemClock {
    pub fn new() -> Self {
        Self(Instant::now())
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Duration {
        self.0.elapsed()
    }
}

/// Wall-clock time source for snooze wake-ups (I12), injected so tests
/// control it. Separate from [`Clock`], which is monotonic and does not
/// say what time it is.
pub trait WallClock: Send + Sync {
    /// The current UTC time as `YYYY-MM-DDTHH:MM:SS[.fff]Z`.
    fn now_ts(&self) -> String;
}

/// Real wall clock: the system's UTC time.
pub struct SystemWallClock;

impl WallClock for SystemWallClock {
    fn now_ts(&self) -> String {
        crate::db::writers::now_iso()
    }
}

/// Wakes expired snoozes (I12) on the writer connection, at the time its
/// wall clock reads.
pub struct SnoozeWaker {
    db: Arc<Db>,
    clock: Arc<dyn WallClock>,
}

impl SnoozeWaker {
    pub fn new(db: Arc<Db>, clock: Arc<dyn WallClock>) -> Self {
        Self { db, clock }
    }

    /// A waker on the system wall clock.
    pub fn system(db: Arc<Db>) -> Self {
        Self::new(db, Arc::new(SystemWallClock))
    }

    /// Runs [`wake_expired_snoozes`] at the current wall-clock time;
    /// returns the woken PR ids.
    pub fn wake(&self) -> DbResult<Vec<String>> {
        let now = self.clock.now_ts();
        self.db.write(|c| wake_expired_snoozes(c, &now))
    }

    /// Waiting PRs of `me` whose reminder (I14) is due at the wall-clock
    /// time. Read-only: no bucket change, no gh.
    pub fn due_reminders(&self, me: &str) -> DbResult<Vec<InboxItem>> {
        let now = self.clock.now_ts();
        self.db.write(|c| due_waiting_reminders(c, me, &now))
    }

    /// Due reminders (I14) for every account login, at the wall-clock time.
    fn due_reminders_all(&self) -> DbResult<Vec<InboxItem>> {
        let logins = self.db.read(|c| {
            let mut st = c.prepare("SELECT login FROM account")?;
            Ok(st
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?)
        })?;
        let mut out = Vec::new();
        for me in logins {
            out.extend(self.due_reminders(&me)?);
        }
        Ok(out)
    }
}

/// Runs one sync (in the app: `sync::discovery`). Injected so tests use a
/// fake.
pub trait SyncRunner: Send + Sync {
    type Error: Send;
    fn run(&self) -> impl Future<Output = Result<(), Self::Error>> + Send;
    /// The rate limits as the last run left them; none if it did not look.
    fn rate_samples(&self) -> Vec<RateSample> {
        Vec::new()
    }
}

struct State {
    base_interval: Duration,
    last_start: Option<Duration>,
    backoff: Backoff,
    /// When a back-off ends: the limit's reset, on the scheduler's clock.
    backoff_until: Option<Duration>,
}

impl State {
    fn backoff_at(&self, now: Duration) -> Backoff {
        match self.backoff_until {
            Some(t) if now >= t => Backoff::Normal,
            _ => self.backoff,
        }
    }
}

/// Single-flight scheduler: at most one sync runs at any time.
pub struct Scheduler<C: Clock, R: SyncRunner> {
    clock: C,
    runner: R,
    running: AtomicBool,
    state: Mutex<State>,
    waker: Option<SnoozeWaker>,
    /// Due reminders (I14) found by the latest [`Scheduler::tick`].
    due: Mutex<Vec<InboxItem>>,
}

/// Clears the running flag on drop, so an error or a panic in the sync
/// still releases it.
struct RunGuard<'a>(&'a AtomicBool);

impl Drop for RunGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl<C: Clock, R: SyncRunner> Scheduler<C, R> {
    pub fn new(clock: C, runner: R, base_interval: Duration) -> Self {
        Self {
            clock,
            runner,
            running: AtomicBool::new(false),
            state: Mutex::new(State {
                base_interval,
                last_start: None,
                backoff: Backoff::Normal,
                backoff_until: None,
            }),
            waker: None,
            due: Mutex::new(Vec::new()),
        }
    }

    /// Attaches the snooze waker [`Scheduler::tick`] runs (I12).
    pub fn with_snooze_waker(mut self, waker: SnoozeWaker) -> Self {
        self.waker = Some(waker);
        self
    }

    /// One driver tick's sync-independent work: wakes expired snoozes at
    /// the current wall-clock time (I12), whether or not a sync is due,
    /// running or paused, then checks due reminders (I14). Never blocks on a sync and never fails the tick:
    /// a wake error is logged and returned for the caller to ignore.
    /// `None` when no waker is attached.
    pub fn tick(&self) -> Option<Result<Vec<String>, DbError>> {
        let waker = self.waker.as_ref()?;
        let out = waker.wake();
        if let Err(e) = &out {
            tracing::warn!(error = %e, "snooze wake-up failed; tick continues");
        }
        // Due-reminder check (I14): read-only, no sync, no gh, no bucket change.
        match waker.due_reminders_all() {
            Ok(v) => *self.due.lock().unwrap_or_else(|e| e.into_inner()) = v,
            Err(e) => tracing::warn!(error = %e, "reminder check failed; tick continues"),
        }
        Some(out)
    }

    /// Due reminders (I14) found by the latest [`Scheduler::tick`]; read-only.
    pub fn due_reminders(&self) -> Vec<InboxItem> {
        self.due.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Updates the settings interval.
    pub fn set_base_interval(&self, d: Duration) {
        self.lock().base_interval = d;
    }

    /// Feeds fresh rate-limit samples (gh sampling / `rate_limit_log`).
    pub fn observe_rate_limits(&self, samples: &[RateSample]) {
        let wall = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        // The latest reset among the samples that ask for a back-off. A sample
        // without one holds until fresh samples replace it.
        let reset = samples
            .iter()
            .filter(|s| backoff_for(s.remaining, s.limit) != Backoff::Normal)
            .map(|s| s.reset)
            .max()
            .filter(|r| *r > 0);
        let now = self.clock.now();
        let mut s = self.lock();
        s.backoff = backoff_from(samples);
        s.backoff_until =
            reset.map(|r| now + Duration::from_secs(u64::from(r).saturating_sub(wall).max(60)));
    }

    pub fn backoff(&self) -> Backoff {
        let now = self.clock.now();
        self.lock().backoff_at(now)
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Acquire)
    }

    /// Current interval after back-off; `None` while paused.
    pub fn current_interval(&self) -> Option<Duration> {
        let s = self.lock();
        effective_interval(s.base_interval, s.backoff_at(self.clock.now()))
    }

    /// When the next interval tick is due; `None` while paused. Never run
    /// means due now.
    pub fn next_due(&self) -> Option<Duration> {
        let s = self.lock();
        let iv = effective_interval(s.base_interval, s.backoff_at(self.clock.now()))?;
        Some(match s.last_start {
            None => self.clock.now(),
            Some(t) => t.saturating_add(iv),
        })
    }

    /// Starts exactly one sync for `t`, or refuses it. A trigger that
    /// arrives while a sync runs is refused, not queued.
    pub async fn trigger(&self, t: Trigger) -> Result<Result<(), R::Error>, Refused> {
        if self
            .running
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err(Refused::AlreadyRunning);
        }
        let guard = RunGuard(&self.running);
        {
            let mut s = self.lock();
            let now = self.clock.now();
            let Some(iv) = effective_interval(s.base_interval, s.backoff_at(now)) else {
                return Err(Refused::Paused);
            };
            if t == Trigger::Interval
                && let Some(last) = s.last_start
                && now.saturating_sub(last) < iv
            {
                return Err(Refused::NotDue);
            }
            s.last_start = Some(now);
        }
        let out = self.runner.run().await;
        let samples = self.runner.rate_samples();
        if !samples.is_empty() {
            self.observe_rate_limits(&samples);
        }
        drop(guard);
        Ok(out)
    }
}
