//! Gate for S8 (single-flight, triggers) and S10 (rate-limit back-off).
//! Injected clock and fake sync runner: no sleeping, no gh.

use super::scheduler::*;
use crate::gh::check::RateSample;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;
use tokio::sync::{Barrier, Notify};

const BASE: Duration = Duration::from_secs(300);

#[derive(Clone, Default)]
struct FakeClock(Arc<AtomicU64>);

impl FakeClock {
    fn set(&self, secs: u64) {
        self.0.store(secs, Ordering::SeqCst);
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Duration {
        Duration::from_secs(self.0.load(Ordering::SeqCst))
    }
}

/// Counts runs. When `hold` is set, each run waits for `release`; `entered`
/// is notified once a run is inside. `fail_first`/`panic_first` make the
/// first run error or panic.
#[derive(Clone, Default)]
struct FakeRunner {
    runs: Arc<AtomicUsize>,
    hold: bool,
    entered: Arc<Notify>,
    release: Arc<Notify>,
    fail_first: bool,
    panic_first: bool,
}

impl SyncRunner for FakeRunner {
    type Error = String;
    fn run(&self) -> impl std::future::Future<Output = Result<(), String>> + Send {
        let me = self.clone();
        async move {
            let n = me.runs.fetch_add(1, Ordering::SeqCst);
            if me.hold {
                me.entered.notify_one();
                me.release.notified().await;
            }
            if me.panic_first && n == 0 {
                panic!("sync blew up");
            }
            if me.fail_first && n == 0 {
                return Err("boom".into());
            }
            Ok(())
        }
    }
}

fn sched(r: FakeRunner) -> (Arc<Scheduler<FakeClock, FakeRunner>>, FakeClock) {
    let c = FakeClock::default();
    (Arc::new(Scheduler::new(c.clone(), r, BASE)), c)
}

fn sample(remaining: u32, limit: u32) -> RateSample {
    RateSample {
        resource: "graphql".into(),
        remaining,
        limit,
        reset: 0,
    }
}

// --- S8 clause 1: a second start while a sync runs is refused, not queued ---

#[tokio::test]
async fn second_start_while_running_is_refused_not_queued() {
    let r = FakeRunner {
        hold: true,
        ..Default::default()
    };
    let (s, _) = sched(r.clone());
    let s1 = s.clone();
    let first = tokio::spawn(async move { s1.trigger(Trigger::Manual).await });
    r.entered.notified().await;
    assert!(s.is_running());
    for t in [Trigger::Manual, Trigger::Focus, Trigger::Interval] {
        assert_eq!(s.trigger(t).await.unwrap_err(), Refused::AlreadyRunning);
    }
    r.release.notify_one();
    assert_eq!(first.await.unwrap(), Ok(Ok(())));
    // Refused starts were dropped, not queued: still exactly one run.
    assert_eq!(r.runs.load(Ordering::SeqCst), 1);
    assert!(!s.is_running());
    // And nothing runs later on its own.
    tokio::task::yield_now().await;
    assert_eq!(r.runs.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn concurrent_starts_run_exactly_one_sync() {
    for t in [Trigger::Manual, Trigger::Focus, Trigger::Interval] {
        let r = FakeRunner {
            hold: true,
            ..Default::default()
        };
        let (s, _) = sched(r.clone());
        const N: usize = 32;
        let gate = Arc::new(Barrier::new(N));
        let mut set = tokio::task::JoinSet::new();
        for _ in 0..N {
            let (s, g) = (s.clone(), gate.clone());
            set.spawn(async move {
                g.wait().await;
                s.trigger(t).await
            });
        }
        // While the one started sync is held, every other start must return
        // refused on its own: nothing waits (queues) behind the guard, and a
        // second run would block here too and time out.
        for _ in 0..N - 1 {
            let got = tokio::time::timeout(Duration::from_secs(10), set.join_next())
                .await
                .unwrap_or_else(|_| panic!("{t:?}: a start queued or ran twice"))
                .unwrap()
                .unwrap();
            assert_eq!(got.unwrap_err(), Refused::AlreadyRunning, "{t:?}");
        }
        r.entered.notified().await;
        assert_eq!(r.runs.load(Ordering::SeqCst), 1, "{t:?}");
        r.release.notify_one();
        let last = set.join_next().await.unwrap().unwrap();
        assert_eq!(last, Ok(Ok(())), "{t:?}");
        assert_eq!(r.runs.load(Ordering::SeqCst), 1, "{t:?}");
    }
}

#[tokio::test]
async fn guard_released_after_sync_error() {
    let r = FakeRunner {
        fail_first: true,
        ..Default::default()
    };
    let (s, _) = sched(r.clone());
    assert_eq!(s.trigger(Trigger::Manual).await, Ok(Err("boom".into())));
    assert!(!s.is_running());
    assert_eq!(s.trigger(Trigger::Manual).await, Ok(Ok(())));
    assert_eq!(r.runs.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn guard_released_after_sync_panic() {
    let r = FakeRunner {
        panic_first: true,
        ..Default::default()
    };
    let (s, _) = sched(r.clone());
    let s1 = s.clone();
    let j = tokio::spawn(async move { s1.trigger(Trigger::Manual).await }).await;
    assert!(j.unwrap_err().is_panic());
    assert!(!s.is_running());
    assert_eq!(s.trigger(Trigger::Focus).await, Ok(Ok(())));
    assert_eq!(r.runs.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn refusals_for_pause_and_not_due_release_the_guard() {
    let r = FakeRunner::default();
    let (s, _) = sched(r.clone());
    assert_eq!(s.trigger(Trigger::Interval).await, Ok(Ok(())));
    assert_eq!(s.trigger(Trigger::Interval).await, Err(Refused::NotDue));
    assert!(!s.is_running());
    s.observe_rate_limits(&[sample(0, 5000)]);
    assert_eq!(s.trigger(Trigger::Manual).await, Err(Refused::Paused));
    assert!(!s.is_running());
    s.observe_rate_limits(&[sample(5000, 5000)]);
    assert_eq!(s.trigger(Trigger::Manual).await, Ok(Ok(())));
}

// --- S8 clause 2: interval, focus and manual triggers each start exactly one sync ---

#[tokio::test]
async fn each_trigger_starts_exactly_one_sync() {
    for t in [Trigger::Interval, Trigger::Focus, Trigger::Manual] {
        let r = FakeRunner::default();
        let (s, _) = sched(r.clone());
        assert_eq!(s.trigger(t).await, Ok(Ok(())), "{t:?}");
        assert_eq!(r.runs.load(Ordering::SeqCst), 1, "{t:?}");
    }
}

#[tokio::test]
async fn interval_starts_once_per_elapsed_interval() {
    let r = FakeRunner::default();
    let (s, c) = sched(r.clone());
    c.set(1000);
    assert_eq!(s.next_due(), Some(Duration::from_secs(1000)));
    assert_eq!(s.trigger(Trigger::Interval).await, Ok(Ok(())));
    assert_eq!(s.next_due(), Some(Duration::from_secs(1300)));
    c.set(1299);
    assert_eq!(s.trigger(Trigger::Interval).await, Err(Refused::NotDue));
    c.set(1300);
    assert_eq!(s.trigger(Trigger::Interval).await, Ok(Ok(())));
    // A second tick at the same instant does not start another sync.
    assert_eq!(s.trigger(Trigger::Interval).await, Err(Refused::NotDue));
    assert_eq!(r.runs.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn focus_and_manual_start_regardless_of_interval_and_reset_it() {
    let r = FakeRunner::default();
    let (s, c) = sched(r.clone());
    assert_eq!(s.trigger(Trigger::Interval).await, Ok(Ok(())));
    c.set(10);
    assert_eq!(s.trigger(Trigger::Focus).await, Ok(Ok(())));
    c.set(20);
    assert_eq!(s.trigger(Trigger::Manual).await, Ok(Ok(())));
    assert_eq!(r.runs.load(Ordering::SeqCst), 3);
    // The interval counts from the latest start.
    assert_eq!(s.next_due(), Some(Duration::from_secs(320)));
    c.set(319);
    assert_eq!(s.trigger(Trigger::Interval).await, Err(Refused::NotDue));
}

#[tokio::test]
async fn settings_interval_change_applies() {
    let r = FakeRunner::default();
    let (s, c) = sched(r.clone());
    assert_eq!(s.trigger(Trigger::Interval).await, Ok(Ok(())));
    s.set_base_interval(Duration::from_secs(60));
    c.set(59);
    assert_eq!(s.trigger(Trigger::Interval).await, Err(Refused::NotDue));
    c.set(60);
    assert_eq!(s.trigger(Trigger::Interval).await, Ok(Ok(())));
}

// --- S8 clause 3: back-off doubles the interval under 20% remaining and pauses under 5%, table-driven ---

#[test]
fn backoff_table_with_exact_boundaries() {
    use Backoff::*;
    let table: &[(u32, u32, Backoff)] = &[
        (5000, 5000, Normal),
        (1001, 5000, Normal),
        (1000, 5000, Normal), // exactly 20%: not under
        (999, 5000, Doubled), // just under 20%
        (251, 5000, Doubled),
        (250, 5000, Doubled), // exactly 5%: not under
        (249, 5000, Paused),  // just under 5%
        (1, 5000, Paused),
        (0, 5000, Paused), // nothing left
        (20, 100, Normal),
        (19, 100, Doubled),
        (5, 100, Doubled),
        (4, 100, Paused),
        (0, 0, Normal),  // missing/zero limit: no data, no divide by zero
        (10, 0, Normal), // zero limit with remaining: still no data
        (u32::MAX, u32::MAX, Normal),
        (u32::MAX / 5 - 1, u32::MAX, Doubled), // no overflow at the top
        (u32::MAX / 20 - 1, u32::MAX, Paused),
    ];
    for &(rem, lim, want) in table {
        assert_eq!(backoff_for(rem, lim), want, "remaining={rem} limit={lim}");
    }
}

#[test]
fn backoff_table_interval() {
    let table: &[(Backoff, Option<Duration>)] = &[
        (Backoff::Normal, Some(BASE)),
        (Backoff::Doubled, Some(BASE * 2)),
        (Backoff::Paused, None),
    ];
    for &(b, want) in table {
        assert_eq!(effective_interval(BASE, b), want, "{b:?}");
    }
    assert_eq!(
        effective_interval(Duration::MAX, Backoff::Doubled),
        Some(Duration::MAX)
    );
}

#[test]
fn backoff_from_samples_takes_worst_and_missing_is_normal() {
    assert_eq!(backoff_from(&[]), Backoff::Normal);
    assert_eq!(backoff_from(&[sample(0, 0)]), Backoff::Normal);
    assert_eq!(
        backoff_from(&[sample(5000, 5000), sample(999, 5000)]),
        Backoff::Doubled
    );
    assert_eq!(
        backoff_from(&[sample(249, 5000), sample(999, 5000), sample(5000, 5000)]),
        Backoff::Paused
    );
}

#[tokio::test]
async fn scheduler_applies_backoff_table() {
    // (remaining, limit, interval after back-off, manual start allowed)
    let table: &[(u32, u32, Option<u64>, bool)] = &[
        (1000, 5000, Some(300), true),
        (999, 5000, Some(600), true),
        (250, 5000, Some(600), true),
        (249, 5000, None, false),
        (0, 5000, None, false),
        (0, 0, Some(300), true),
    ];
    for &(rem, lim, iv, allowed) in table {
        let r = FakeRunner::default();
        let (s, c) = sched(r.clone());
        s.observe_rate_limits(&[sample(rem, lim)]);
        assert_eq!(
            s.current_interval(),
            iv.map(Duration::from_secs),
            "{rem}/{lim}"
        );
        let got = s.trigger(Trigger::Manual).await;
        if allowed {
            assert_eq!(got, Ok(Ok(())), "{rem}/{lim}");
            // Interval tick honours the backed-off interval exactly.
            let iv = iv.unwrap();
            c.set(iv - 1);
            assert_eq!(s.trigger(Trigger::Interval).await, Err(Refused::NotDue));
            c.set(iv);
            assert_eq!(s.trigger(Trigger::Interval).await, Ok(Ok(())));
            assert_eq!(r.runs.load(Ordering::SeqCst), 2, "{rem}/{lim}");
        } else {
            assert_eq!(got, Err(Refused::Paused), "{rem}/{lim}");
            assert_eq!(s.next_due(), None);
            for t in [Trigger::Interval, Trigger::Focus] {
                assert_eq!(s.trigger(t).await, Err(Refused::Paused));
            }
            assert_eq!(r.runs.load(Ordering::SeqCst), 0, "{rem}/{lim}");
        }
    }
}
