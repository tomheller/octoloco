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

// --- I12: every tick wakes expired snoozes, with or without a sync ---

mod snooze_tick {
    use super::*;
    use crate::db::writers::epoch_to_iso;
    use crate::db::{Db, DbError};
    use crate::inbox::disposition::snooze;
    use std::sync::atomic::AtomicBool;

    /// Wall time at scheduler-clock zero: 2026-11-20T10:00:00Z.
    const T0: i64 = 1_795_168_800;

    fn at(secs: i64) -> String {
        epoch_to_iso(T0 + secs)
    }

    /// Wall clock driven by the same injected [`FakeClock`] as the
    /// scheduler; `broken` makes it return a non-timestamp.
    #[derive(Clone)]
    struct FakeWall {
        clock: FakeClock,
        broken: Arc<AtomicBool>,
    }

    impl WallClock for FakeWall {
        fn now_ts(&self) -> String {
            if self.broken.load(Ordering::SeqCst) {
                return "not a time".into();
            }
            let secs = self.clock.now().as_secs();
            at(i64::try_from(secs).unwrap())
        }
    }

    struct Fixture {
        dir: std::path::PathBuf,
        db: Arc<Db>,
        s: Arc<Scheduler<FakeClock, FakeRunner>>,
        clock: FakeClock,
        wall: FakeWall,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn fixture(tag: &str, r: FakeRunner) -> Fixture {
        let dir = std::env::temp_dir().join(format!(
            "octoloco-sched-snooze-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = Arc::new(Db::open(&dir.join("t.db")).unwrap());
        let clock = FakeClock::default();
        let wall = FakeWall {
            clock: clock.clone(),
            broken: Arc::default(),
        };
        let waker = SnoozeWaker::new(Arc::clone(&db), Arc::new(wall.clone()));
        let s = Arc::new(Scheduler::new(clock.clone(), r, BASE).with_snooze_waker(waker));
        Fixture {
            dir,
            db,
            s,
            clock,
            wall,
        }
    }

    impl Fixture {
        fn snooze(&self, pr: &str, until: &str) {
            self.db.write(|c| snooze(c, pr, until)).unwrap();
        }

        fn state(&self, pr: &str) -> (String, Option<String>) {
            self.db
                .read(|c| {
                    Ok(c.query_row(
                        "SELECT disposition, snoozed_until FROM pr_local_state WHERE pr_id = ?1",
                        [pr],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )?)
                })
                .unwrap()
        }

        /// The interval driver's tick: sync-independent work first, then
        /// the interval trigger when due.
        async fn drive_tick(&self) -> Option<Result<Result<(), String>, Refused>> {
            self.s.tick();
            if self.s.next_due().is_some_and(|d| d <= self.clock.now()) {
                Some(self.s.trigger(Trigger::Interval).await)
            } else {
                None
            }
        }
    }

    /// Runs one tick; the woken ids (panics if the wake failed).
    fn woken(f: &Fixture) -> Vec<String> {
        f.s.tick().expect("waker attached").expect("wake succeeded")
    }

    fn v(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|x| x.to_string()).collect()
    }

    fn inbox() -> (String, Option<String>) {
        ("INBOX".into(), None)
    }

    fn snoozed(until: &str) -> (String, Option<String>) {
        ("SNOOZED".into(), Some(until.into()))
    }

    #[tokio::test]
    async fn tick_wakes_with_current_time_when_no_sync_runs() {
        let r = FakeRunner::default();
        let f = fixture("nosync", r.clone());
        // A sync at t=0, then a snooze that expires 30s later, between syncs.
        assert_eq!(f.s.trigger(Trigger::Manual).await, Ok(Ok(())));
        f.snooze("P1", &at(30));
        f.snooze("P2", &at(120));

        // t=29: not expired yet; no sync is due.
        f.clock.set(29);
        assert_eq!(f.drive_tick().await, None);
        assert_eq!(f.state("P1"), snoozed(&at(30)));

        // t=60: the next tick wakes P1 with no sync running that tick.
        f.clock.set(60);
        assert_eq!(f.s.trigger(Trigger::Interval).await, Err(Refused::NotDue));
        assert_eq!(woken(&f), v(&["P1"]));
        assert_eq!(f.state("P1"), inbox());
        assert_eq!(f.state("P2"), snoozed(&at(120)));

        // t=120: the tick passes the clock's current time (exactly the
        // expiry), still with no sync.
        f.clock.set(120);
        assert_eq!(f.drive_tick().await, None);
        assert_eq!(f.state("P2"), inbox());
        assert_eq!(r.runs.load(Ordering::SeqCst), 1, "no sync ran on any tick");
    }

    #[tokio::test]
    async fn tick_wakes_while_a_sync_runs_and_while_paused() {
        let r = FakeRunner {
            hold: true,
            ..Default::default()
        };
        let f = fixture("busy", r.clone());
        f.snooze("P1", &at(10));
        f.snooze("P2", &at(20));
        let s1 = f.s.clone();
        let held = tokio::spawn(async move { s1.trigger(Trigger::Manual).await });
        r.entered.notified().await;
        assert!(f.s.is_running());

        // A sync is running: the tick does not wait for it.
        f.clock.set(10);
        assert_eq!(woken(&f), v(&["P1"]));
        assert_eq!(f.state("P1"), inbox());
        r.release.notify_one();
        assert_eq!(held.await.unwrap(), Ok(Ok(())));

        // Rate limits pause syncing: the tick still wakes.
        f.s.observe_rate_limits(&[sample(0, 5000)]);
        f.clock.set(1000);
        assert_eq!(f.drive_tick().await, None);
        assert_eq!(f.state("P2"), inbox());
        assert_eq!(r.runs.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn wake_failure_stops_neither_the_tick_nor_a_sync() {
        let r = FakeRunner::default();
        let f = fixture("fail", r.clone());
        f.snooze("P1", &at(5));
        f.clock.set(10);
        f.wall.broken.store(true, Ordering::SeqCst);

        // The failed wake is reported, not raised; the due sync still runs.
        assert!(matches!(
            f.s.tick(),
            Some(Err(DbError::InvalidLocalState { field: "now", .. }))
        ));
        assert_eq!(f.drive_tick().await, Some(Ok(Ok(()))));
        assert_eq!(r.runs.load(Ordering::SeqCst), 1);
        assert_eq!(f.state("P1"), snoozed(&at(5)));

        // The next good tick wakes it.
        f.wall.broken.store(false, Ordering::SeqCst);
        assert_eq!(woken(&f), v(&["P1"]));
        assert_eq!(f.state("P1"), inbox());
    }

    #[tokio::test]
    async fn tick_without_a_waker_does_nothing() {
        let (s, _) = sched(FakeRunner::default());
        assert!(s.tick().is_none());
    }

    #[test]
    fn system_wall_clock_is_a_wake_timestamp() {
        let ts = SystemWallClock.now_ts();
        assert_eq!(ts.len(), 20, "{ts}");
        assert!(ts.ends_with('Z'), "{ts}");
    }
}

// --- I14: ticks surface due reminders without a sync or a bucket change ---

mod reminder_tick {
    use super::*;
    use crate::db::{Db, reminders::set_pr_reminder};
    use crate::inbox::recompute_derived;

    const NOW: &str = "2026-11-22T12:00:00Z";

    /// Wall clock that follows the injected scheduler clock from 12:00:00Z.
    struct Wall(FakeClock);

    impl WallClock for Wall {
        fn now_ts(&self) -> String {
            let s = 12 * 3600 + self.0.now().as_secs();
            format!(
                "2026-11-22T{:02}:{:02}:{:02}Z",
                s / 3600,
                s / 60 % 60,
                s % 60
            )
        }
    }

    #[tokio::test]
    async fn due_reminder_appears_on_next_tick_without_sync_or_bucket_change() {
        let dir = std::env::temp_dir().join(format!("octoloco-sched-rem-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = Arc::new(Db::open(&dir.join("t.db")).unwrap());
        db.write(|c| {
            c.execute_batch(
                "INSERT INTO account (id, login) VALUES (1, 'tom');
                 INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
                 INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'app', 'acme/app');
                 INSERT INTO pull_request (node_id, repo_id, number, title, url, author_login,
                     state, is_draft, created_at, remote_updated_at, summary_fetched_at)
                 VALUES ('W1', 1, 1, 'W1', 'https://example.invalid/1', 'alice',
                     'OPEN', 0, '2026-11-22T12:00:00Z', '2026-11-22T12:00:00Z', '2026-11-22T12:00:00Z');",
            )?;
            let tx = c.transaction()?;
            recompute_derived(&tx, &["W1".into()], "tom", NOW)?;
            tx.commit()?;
            c.execute("UPDATE pr_derived SET bucket = 'WAITING'", [])?;
            set_pr_reminder(c, "W1", "2026-11-22T12:00:30Z", NOW)
        })
        .unwrap();
        let bucket = || {
            db.read(|c| {
                Ok(c.query_row("SELECT bucket FROM pr_derived", [], |r| {
                    r.get::<_, String>(0)
                })?)
            })
            .unwrap()
        };
        let r = FakeRunner::default();
        let clock = FakeClock::default();
        let waker = SnoozeWaker::new(Arc::clone(&db), Arc::new(Wall(clock.clone())));
        let s = Scheduler::new(clock.clone(), r.clone(), BASE).with_snooze_waker(waker);
        assert_eq!(s.trigger(Trigger::Manual).await, Ok(Ok(())));

        // Between syncs: not due at t=29, due at t=30; no sync runs.
        clock.set(29);
        assert!(s.tick().is_some());
        assert!(s.due_reminders().is_empty());
        clock.set(30);
        assert_eq!(s.trigger(Trigger::Interval).await, Err(Refused::NotDue));
        assert!(s.tick().is_some());
        let due = s.due_reminders();
        assert_eq!(
            due.iter().map(|i| i.node_id.as_str()).collect::<Vec<_>>(),
            ["W1"]
        );
        assert_eq!(bucket(), "WAITING");
        assert_eq!(r.runs.load(Ordering::SeqCst), 1, "no sync, so no gh");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A pause ends when the limit resets, even though no sync ran to say so.
#[test]
fn a_rate_limit_pause_ends_at_the_reset() {
    let (s, clock) = sched(FakeRunner::default());
    let mut spent = sample(1, 5000);
    spent.reset = 1;
    s.observe_rate_limits(&[spent]);
    assert_eq!(s.backoff(), Backoff::Paused);
    clock.0.fetch_add(3600, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(s.backoff(), Backoff::Normal);
}
