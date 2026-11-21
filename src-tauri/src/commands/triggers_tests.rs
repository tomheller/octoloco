//! Tests for S8 (#27): the `refresh` command, the settings-interval driver
//! and the window-focus handler, all through the single-flight scheduler.
//! Fake clock, fake sleeper, fake runner: no real sleeps, no window, no gh.

use super::*;
use crate::sync::scheduler::Scheduler;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use tokio::sync::Notify;

#[derive(Clone, Default)]
struct FakeClock(Arc<AtomicU64>);

impl FakeClock {
    fn secs(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
    fn advance(&self, d: Duration) {
        self.0.fetch_add(d.as_secs(), Ordering::SeqCst);
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Duration {
        Duration::from_secs(self.secs())
    }
}

/// Records the clock time of every run. With `hold`, each run waits for
/// `release` after notifying `entered`.
#[derive(Clone, Default)]
struct FakeRunner {
    clock: FakeClock,
    starts: Arc<Mutex<Vec<u64>>>,
    hold: bool,
    entered: Arc<Notify>,
    release: Arc<Notify>,
}

impl FakeRunner {
    fn held(clock: &FakeClock) -> Self {
        Self {
            clock: clock.clone(),
            hold: true,
            ..Default::default()
        }
    }
    fn starts(&self) -> Vec<u64> {
        self.starts.lock().unwrap().clone()
    }
    fn runs(&self) -> usize {
        self.starts.lock().unwrap().len()
    }
}

impl SyncRunner for FakeRunner {
    type Error = String;
    fn run(&self) -> impl Future<Output = Result<(), String>> + Send {
        let me = self.clone();
        async move {
            me.starts.lock().unwrap().push(me.clock.secs());
            if me.hold {
                me.entered.notify_one();
                me.release.notified().await;
            }
            Ok(())
        }
    }
}

type TestSched = Arc<Scheduler<FakeClock, FakeRunner>>;

fn sched(r: &FakeRunner, base: Duration) -> TestSched {
    Arc::new(Scheduler::new(r.clock.clone(), r.clone(), base))
}

fn tokio_spawn(f: BoxedSync) {
    tokio::spawn(f);
}

/// Waits (without sleeping) until the scheduler is idle again.
/// Panics instead of hanging if the scheduler never goes idle.
async fn until_idle(s: &TestSched) {
    for _ in 0..100_000 {
        if !s.is_running() {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("the sync never finished");
}

/// Waits until a held run is inside the runner; panics instead of hanging
/// when no sync ever starts (e.g. the scheduler was bypassed).
async fn entered(r: &FakeRunner) {
    tokio::time::timeout(Duration::from_secs(5), r.entered.notified())
        .await
        .expect("no sync started");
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
    let dir = std::env::temp_dir().join(format!("octoloco-s8-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = Arc::new(Db::open(&dir.join("t.db")).unwrap());
    TempDb { db, dir }
}

fn set_interval_setting(db: &Db, secs: u32) {
    db.write(|c| {
        let mut s = settings::load(c)?;
        s.sync_interval_s = secs;
        settings::save(c, &s)
    })
    .unwrap();
}

// --- S8 clause 1 (#27): refresh is registered, starts one sync through the scheduler, refused while one runs ---

#[test]
fn refresh_command_is_registered_in_the_bindings() {
    let path = std::env::temp_dir().join(format!("octoloco-s8-bindings-{}.ts", std::process::id()));
    crate::ipc_builder()
        .export(specta_typescript::Typescript::default(), &path)
        .unwrap();
    let ts = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert!(
        ts.contains(
            "refresh: (options?: InvokeOptions) => __TAURI_INVOKE<TriggerOutcome>(\"refresh\""
        ),
        "{ts}"
    );
    assert!(ts.contains("export type TriggerOutcome"), "{ts}");
    for v in [
        "\"Started\"",
        "\"AlreadyRunning\"",
        "\"Paused\"",
        "\"Unavailable\"",
    ] {
        assert!(ts.contains(v), "TriggerOutcome lacks {v}");
    }
    let committed = std::fs::read_to_string(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(crate::BINDINGS_PATH),
    )
    .unwrap();
    assert!(committed.contains("__TAURI_INVOKE<TriggerOutcome>(\"refresh\""));
}

#[tokio::test]
async fn refresh_starts_exactly_one_sync_and_returns_while_it_runs() {
    let clock = FakeClock::default();
    let r = FakeRunner::held(&clock);
    let s = sched(&r, Duration::from_secs(300));
    let out = refresh_with(Some(Arc::clone(&s)), tokio_spawn).await;
    assert_eq!(out, TriggerOutcome::Started);
    entered(&r).await;
    assert!(s.is_running(), "the sync runs in the background");
    assert_eq!(r.runs(), 1);
    r.release.notify_one();
    until_idle(&s).await;
    assert_eq!(r.runs(), 1);
}

#[tokio::test]
async fn refresh_while_a_sync_runs_is_already_running_not_a_second_sync() {
    let clock = FakeClock::default();
    let r = FakeRunner::held(&clock);
    let s = sched(&r, Duration::from_secs(300));
    assert_eq!(
        refresh_with(Some(Arc::clone(&s)), tokio_spawn).await,
        TriggerOutcome::Started
    );
    entered(&r).await;
    for _ in 0..3 {
        assert_eq!(
            refresh_with(Some(Arc::clone(&s)), tokio_spawn).await,
            TriggerOutcome::AlreadyRunning
        );
    }
    r.release.notify_one();
    until_idle(&s).await;
    tokio::task::yield_now().await;
    assert_eq!(r.runs(), 1, "refused refreshes were neither run nor queued");
}

#[tokio::test]
async fn refresh_uses_the_manual_trigger_so_it_ignores_the_interval() {
    // A sync just ran at t=0 with a 300s interval: an Interval trigger would
    // be NotDue, the Manual trigger still starts.
    let clock = FakeClock::default();
    let r = FakeRunner {
        clock: clock.clone(),
        ..Default::default()
    };
    let s = sched(&r, Duration::from_secs(300));
    assert_eq!(
        refresh_with(Some(Arc::clone(&s)), tokio_spawn).await,
        TriggerOutcome::Started
    );
    clock.advance(Duration::from_secs(1));
    assert_eq!(
        refresh_with(Some(Arc::clone(&s)), tokio_spawn).await,
        TriggerOutcome::Started
    );
    assert_eq!(r.starts(), vec![0, 1]);
}

#[tokio::test]
async fn refresh_without_a_scheduler_is_unavailable() {
    let out = refresh_with::<FakeClock, FakeRunner, _>(None, tokio_spawn).await;
    assert_eq!(out, TriggerOutcome::Unavailable);
}

#[test]
fn refresh_outcomes_serialize_as_typed_codes() {
    assert_eq!(
        serde_json::to_string(&TriggerOutcome::Started).unwrap(),
        "\"Started\""
    );
    assert_eq!(
        serde_json::to_string(&TriggerOutcome::AlreadyRunning).unwrap(),
        "\"AlreadyRunning\""
    );
}

/// Compile-time proof that the app's concrete runner (real gh client, Tauri
/// sink) yields a `Send` future and that the app scheduler is shareable.
#[test]
fn app_sync_runner_future_is_send() {
    fn assert_send<T: Send>(_: &T) {}
    fn assert_send_sync<T: Send + Sync>() {}
    fn check(r: &AppSyncRunner) {
        let fut = r.run();
        assert_send(&fut);
    }
    let _ = check as fn(&AppSyncRunner);
    assert_send_sync::<AppScheduler>();
    assert_send_sync::<Arc<AppScheduler>>();
}

// --- S8 clause 2 (#27): the interval comes from sync_interval_s and a changed setting takes effect without restart ---

#[test]
fn interval_is_read_from_the_sync_interval_s_setting() {
    let t = temp_db("read");
    assert_eq!(read_interval(&t.db), Duration::from_secs(120), "default");
    set_interval_setting(&t.db, 45);
    assert_eq!(read_interval(&t.db), Duration::from_secs(45));
    set_interval_setting(&t.db, 900);
    assert_eq!(read_interval(&t.db), Duration::from_secs(900));
    set_interval_setting(&t.db, 0);
    assert_eq!(read_interval(&t.db), MIN_INTERVAL, "floored, never zero");
}

/// Sleeps by advancing the fake clock; after each sleep runs `hook(now)`;
/// stops once the clock passes `until`.
struct FakeSleeper<H: Fn(u64) + Send + Sync> {
    clock: FakeClock,
    until: u64,
    slept: Arc<Mutex<Vec<Duration>>>,
    hook: H,
}

impl<H: Fn(u64) + Send + Sync> Sleeper for FakeSleeper<H> {
    fn sleep(&self, d: Duration) -> impl Future<Output = bool> + Send {
        self.slept.lock().unwrap().push(d);
        self.clock.advance(d);
        let now = self.clock.secs();
        (self.hook)(now);
        let go = now <= self.until;
        async move { go }
    }
}

async fn drive<H: Fn(u64) + Send + Sync>(
    db: &Arc<Db>,
    until: u64,
    hook: H,
) -> (FakeRunner, Vec<Duration>) {
    let clock = FakeClock::default();
    let r = FakeRunner {
        clock: clock.clone(),
        ..Default::default()
    };
    // The scheduler starts with a stale interval: the driver must overwrite
    // it from the setting.
    let s = sched(&r, Duration::from_secs(5000));
    let slept = Arc::new(Mutex::new(Vec::new()));
    let sleeper = FakeSleeper {
        clock: clock.clone(),
        until,
        slept: Arc::clone(&slept),
        hook,
    };
    let reader = Arc::clone(db);
    run_interval(
        s,
        Arc::new(clock),
        move || read_interval(&reader),
        sleeper,
        tokio_spawn,
    )
    .await;
    let slept = slept.lock().unwrap().clone();
    (r, slept)
}

#[tokio::test]
async fn interval_driver_syncs_every_sync_interval_s() {
    let t = temp_db("every");
    set_interval_setting(&t.db, 60);
    let (r, slept) = drive(&t.db, 200, |_| {}).await;
    assert_eq!(r.starts(), vec![0, 60, 120, 180]);
    assert!(slept.iter().all(|d| *d >= MIN_TICK && *d <= MAX_TICK));
}

#[tokio::test]
async fn changed_interval_setting_takes_effect_without_restart() {
    let t = temp_db("change");
    set_interval_setting(&t.db, 600);
    let db = Arc::clone(&t.db);
    let changed = AtomicBool::new(false);
    let (r, _) = drive(&t.db, 100, move |now| {
        if now >= 30 && !changed.swap(true, Ordering::SeqCst) {
            set_interval_setting(&db, 20);
        }
    })
    .await;
    // 600s would mean no second sync before t=600; the new 20s applies at
    // the next tick (t=30, already overdue), then every 20s.
    assert_eq!(r.starts(), vec![0, 30, 50, 70, 90]);
}

#[tokio::test]
async fn lengthened_interval_setting_delays_the_next_sync() {
    let t = temp_db("longer");
    set_interval_setting(&t.db, 30);
    let db = Arc::clone(&t.db);
    let (r, _) = drive(&t.db, 200, move |now| {
        if now == 15 {
            set_interval_setting(&db, 120);
        }
    })
    .await;
    assert_eq!(r.starts(), vec![0, 120]);
}

#[tokio::test]
async fn interval_tick_never_overlaps_a_running_sync() {
    let clock = FakeClock::default();
    let r = FakeRunner::held(&clock);
    let s = sched(&r, Duration::from_secs(60));
    assert_eq!(
        refresh_with(Some(Arc::clone(&s)), tokio_spawn).await,
        TriggerOutcome::Started
    );
    entered(&r).await;
    clock.advance(Duration::from_secs(61));
    let read = || Duration::from_secs(60);
    let (fired, wait) = interval_tick(&s, &clock, &read, tokio_spawn).await;
    assert_eq!(fired, Some(TriggerOutcome::AlreadyRunning));
    assert!(
        wait >= MIN_TICK,
        "a running sync never makes the driver spin"
    );
    r.release.notify_one();
    until_idle(&s).await;
    assert_eq!(r.runs(), 1);
}

// --- S8 clause 3 (#27): a window focus event starts one sync through the scheduler ---

#[test]
fn only_focus_gained_asks_for_a_sync() {
    use tauri::WindowEvent;
    assert_eq!(
        trigger_for_window_event(&WindowEvent::Focused(true)),
        Some(Trigger::Focus)
    );
    assert_eq!(trigger_for_window_event(&WindowEvent::Focused(false)), None);
    assert_eq!(
        trigger_for_window_event(&WindowEvent::Resized(tauri::PhysicalSize::new(800, 600))),
        None
    );
    assert_eq!(
        trigger_for_window_event(&WindowEvent::Moved(tauri::PhysicalPosition::new(0, 0))),
        None
    );
}

#[tokio::test]
async fn focus_event_starts_one_sync_through_the_scheduler() {
    let clock = FakeClock::default();
    let r = FakeRunner::held(&clock);
    let s = sched(&r, Duration::from_secs(300));
    let fut = on_window_event(&s, &tauri::WindowEvent::Focused(true), tokio_spawn)
        .expect("focus gained fires a trigger");
    assert_eq!(r.runs(), 0, "nothing runs until the handler's future runs");
    assert_eq!(fut.await, TriggerOutcome::Started);
    entered(&r).await;
    assert_eq!(r.runs(), 1);
    // A second focus while it runs is refused by the scheduler.
    let again = on_window_event(&s, &tauri::WindowEvent::Focused(true), tokio_spawn).unwrap();
    assert_eq!(again.await, TriggerOutcome::AlreadyRunning);
    r.release.notify_one();
    until_idle(&s).await;
    assert_eq!(r.runs(), 1);
}

#[tokio::test]
async fn focus_starts_even_when_the_interval_is_not_due() {
    let clock = FakeClock::default();
    let r = FakeRunner {
        clock: clock.clone(),
        ..Default::default()
    };
    let s = sched(&r, Duration::from_secs(300));
    for _ in 0..2 {
        let fut = on_window_event(&s, &tauri::WindowEvent::Focused(true), tokio_spawn).unwrap();
        assert_eq!(fut.await, TriggerOutcome::Started);
        clock.advance(Duration::from_secs(1));
    }
    assert_eq!(r.starts(), vec![0, 1]);
}

#[tokio::test]
async fn focus_lost_starts_nothing() {
    let clock = FakeClock::default();
    let r = FakeRunner {
        clock: clock.clone(),
        ..Default::default()
    };
    let s = sched(&r, Duration::from_secs(300));
    assert!(on_window_event(&s, &tauri::WindowEvent::Focused(false), tokio_spawn).is_none());
    tokio::task::yield_now().await;
    assert_eq!(r.runs(), 0);
}

// --- I12 (#144): the production interval tick wakes expired snoozes on every pass ---

const SNOOZED_PR: &str = "PR_kwDOWakeTick0001";
const LATER_PR: &str = "PR_kwDOWakeTick0002";
/// Long past by the system wall clock the app's waker reads.
const PAST: &str = "2020-01-01T00:00:00Z";
/// Far ahead of it.
const FUTURE: &str = "2099-01-01T00:00:00Z";

fn snooze_until(db: &Db, pr: &str, until: &str) {
    db.write(|c| crate::inbox::disposition::snooze(c, pr, until).map(|_| ()))
        .unwrap();
}

fn disposition_of(db: &Db, pr: &str) -> (String, Option<String>) {
    db.read(|c| {
        Ok(c.query_row(
            "SELECT disposition, snoozed_until FROM pr_local_state WHERE pr_id = ?1",
            [pr],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?)
    })
    .unwrap()
}

fn woken(db: &Db, pr: &str) -> bool {
    disposition_of(db, pr) == ("INBOX".to_string(), None)
}

/// The app's scheduler (built as `start_sync` builds it) over a fake clock
/// and runner.
fn app_sched(r: &FakeRunner, base: Duration, db: &Arc<Db>) -> TestSched {
    Arc::new(new_app_scheduler(r.clock.clone(), r.clone(), base, db))
}

#[tokio::test]
async fn wake_interval_tick_wakes_an_expired_snooze_when_no_sync_is_due() {
    let t = temp_db("wake-not-due");
    let clock = FakeClock::default();
    let r = FakeRunner {
        clock: clock.clone(),
        ..Default::default()
    };
    let s = app_sched(&r, Duration::from_secs(60), &t.db);
    let read = || Duration::from_secs(60);
    // A first tick syncs; then the interval is not due for 60s.
    let (fired, _) = interval_tick(&s, &clock, &read, tokio_spawn).await;
    assert_eq!(fired, Some(TriggerOutcome::Started));
    until_idle(&s).await;

    snooze_until(&t.db, SNOOZED_PR, PAST);
    snooze_until(&t.db, LATER_PR, FUTURE);
    clock.advance(Duration::from_secs(1));
    let (fired, _) = interval_tick(&s, &clock, &read, tokio_spawn).await;
    assert_eq!(fired, None, "no sync was due");
    assert!(
        woken(&t.db, SNOOZED_PR),
        "{:?}",
        disposition_of(&t.db, SNOOZED_PR)
    );
    assert_eq!(
        disposition_of(&t.db, LATER_PR),
        ("SNOOZED".to_string(), Some(FUTURE.to_string()))
    );
    assert_eq!(r.runs(), 1, "the wake started no sync");
}

#[tokio::test]
async fn wake_interval_tick_wakes_while_a_sync_is_running() {
    let t = temp_db("wake-running");
    let clock = FakeClock::default();
    let r = FakeRunner::held(&clock);
    let s = app_sched(&r, Duration::from_secs(60), &t.db);
    assert_eq!(
        refresh_with(Some(Arc::clone(&s)), tokio_spawn).await,
        TriggerOutcome::Started
    );
    entered(&r).await;
    snooze_until(&t.db, SNOOZED_PR, PAST);
    clock.advance(Duration::from_secs(61));
    let read = || Duration::from_secs(60);
    let (fired, _) = interval_tick(&s, &clock, &read, tokio_spawn).await;
    assert_eq!(fired, Some(TriggerOutcome::AlreadyRunning));
    assert!(woken(&t.db, SNOOZED_PR), "woken while the sync still runs");
    r.release.notify_one();
    until_idle(&s).await;
    assert_eq!(r.runs(), 1);
}

#[tokio::test]
async fn wake_runs_on_every_pass_of_the_interval_loop() {
    let t = temp_db("wake-loop");
    set_interval_setting(&t.db, 60);
    let clock = FakeClock::default();
    let r = FakeRunner {
        clock: clock.clone(),
        ..Default::default()
    };
    let s = app_sched(&r, Duration::from_secs(60), &t.db);
    // Each sleep snoozes a fresh PR into the past; the next pass wakes it.
    let db = Arc::clone(&t.db);
    let n = Arc::new(AtomicU64::new(0));
    let seen = Arc::clone(&n);
    let sleeper = FakeSleeper {
        clock: clock.clone(),
        until: 100,
        slept: Arc::new(Mutex::new(Vec::new())),
        hook: move |_| {
            let i = seen.fetch_add(1, Ordering::SeqCst);
            snooze_until(&db, &format!("PR_kwDOWakeLoop{i:04}"), PAST);
        },
    };
    let reader = Arc::clone(&t.db);
    run_interval(
        s,
        Arc::new(clock),
        move || read_interval(&reader),
        sleeper,
        tokio_spawn,
    )
    .await;
    // The last hook's PR is snoozed after the final pass; all before it woke.
    let passes = n.load(Ordering::SeqCst);
    assert!(passes >= 3, "{passes}");
    for i in 0..passes - 1 {
        assert!(woken(&t.db, &format!("PR_kwDOWakeLoop{i:04}")), "pass {i}");
    }
}

#[tokio::test]
async fn wake_failure_does_not_stop_the_interval_loop() {
    let t = temp_db("wake-fails");
    set_interval_setting(&t.db, 60);
    // Every wake now fails: its table is gone.
    t.db.write(|c| {
        c.execute_batch("DROP TABLE pr_local_state")?;
        Ok(())
    })
    .unwrap();
    let clock = FakeClock::default();
    let r = FakeRunner {
        clock: clock.clone(),
        ..Default::default()
    };
    let s = app_sched(&r, Duration::from_secs(60), &t.db);
    assert!(matches!(s.tick(), Some(Err(_))), "the wake does fail");
    let slept = Arc::new(Mutex::new(Vec::new()));
    let sleeper = FakeSleeper {
        clock: clock.clone(),
        until: 200,
        slept: Arc::clone(&slept),
        hook: |_| {},
    };
    let reader = Arc::clone(&t.db);
    run_interval(
        s,
        Arc::new(clock),
        move || read_interval(&reader),
        sleeper,
        tokio_spawn,
    )
    .await;
    // The loop kept ticking and syncing on schedule.
    assert_eq!(r.starts(), vec![0, 60, 120, 180]);
    assert!(slept.lock().unwrap().len() > 4);
}

#[test]
fn wake_the_app_scheduler_carries_the_snooze_waker() {
    let t = temp_db("wake-app");
    let r = FakeRunner::default();
    let app = new_app_scheduler(r.clock.clone(), r.clone(), Duration::from_secs(60), &t.db);
    snooze_until(&t.db, SNOOZED_PR, PAST);
    assert_eq!(
        app.tick().map(Result::ok),
        Some(Some(vec![SNOOZED_PR.to_string()]))
    );
    assert!(woken(&t.db, SNOOZED_PR));
    // A bare scheduler has no waker: the helper is what attaches it.
    let bare = Scheduler::new(r.clock.clone(), r.clone(), Duration::from_secs(60));
    assert!(bare.tick().is_none());
    // And start_sync builds the app's scheduler through the helper.
    let lib = include_str!("../lib.rs");
    assert!(
        lib.contains("new_app_scheduler("),
        "start_sync bypasses new_app_scheduler"
    );
}
