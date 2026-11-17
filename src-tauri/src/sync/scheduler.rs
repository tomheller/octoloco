//! Sync scheduler (S8, S10): single-flight starts from interval, focus and
//! manual triggers, with back-off from rate-limit samples. The clock and the
//! sync itself are injected, so tests never sleep and never call gh.

use crate::gh::check::RateSample;
use std::future::Future;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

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

/// Runs one sync (in the app: `sync::discovery`). Injected so tests use a
/// fake.
pub trait SyncRunner: Send + Sync {
    type Error: Send;
    fn run(&self) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

struct State {
    base_interval: Duration,
    last_start: Option<Duration>,
    backoff: Backoff,
}

/// Single-flight scheduler: at most one sync runs at any time.
pub struct Scheduler<C: Clock, R: SyncRunner> {
    clock: C,
    runner: R,
    running: AtomicBool,
    state: Mutex<State>,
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
            }),
        }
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
        self.lock().backoff = backoff_from(samples);
    }

    pub fn backoff(&self) -> Backoff {
        self.lock().backoff
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Acquire)
    }

    /// Current interval after back-off; `None` while paused.
    pub fn current_interval(&self) -> Option<Duration> {
        let s = self.lock();
        effective_interval(s.base_interval, s.backoff)
    }

    /// When the next interval tick is due; `None` while paused. Never run
    /// means due now.
    pub fn next_due(&self) -> Option<Duration> {
        let s = self.lock();
        let iv = effective_interval(s.base_interval, s.backoff)?;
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
            let Some(iv) = effective_interval(s.base_interval, s.backoff) else {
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
        drop(guard);
        Ok(out)
    }
}
