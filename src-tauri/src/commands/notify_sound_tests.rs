//! N14: a new NEEDS_ME item plays a sound when sound alerts are on; a quick
//! action on a notification runs its action.

use std::cell::RefCell;

use super::notify_sound::{
    QuickAction, QuickActionError, QuickActionPort, SoundPort, alert_new_needs_me, run_quick_action,
};

#[derive(Default)]
struct MockSound {
    plays: RefCell<u32>,
}

impl SoundPort for MockSound {
    fn play_alert(&self) {
        *self.plays.borrow_mut() += 1;
    }
}

#[derive(Default)]
struct MockActions {
    calls: RefCell<Vec<(String, String)>>,
    fail: bool,
}

impl MockActions {
    fn record(&self, action: &str, pr_id: &str) -> Result<(), String> {
        self.calls
            .borrow_mut()
            .push((action.to_string(), pr_id.to_string()));
        if self.fail {
            Err("db down".into())
        } else {
            Ok(())
        }
    }
}

impl QuickActionPort for MockActions {
    fn open(&self, pr_id: &str) -> Result<(), String> {
        self.record("open", pr_id)
    }
    fn mark_done(&self, pr_id: &str) -> Result<(), String> {
        self.record("mark_done", pr_id)
    }
    fn pin(&self, pr_id: &str) -> Result<(), String> {
        self.record("pin", pr_id)
    }
}

#[test]
fn clause_1_new_needs_me_item_plays_a_sound_when_sound_alerts_are_on() {
    let sound = MockSound::default();
    assert!(alert_new_needs_me(true, &["pr-1"], &sound));
    assert_eq!(*sound.plays.borrow(), 1);
}

#[test]
fn clause_1_one_sound_per_batch_and_none_when_off_or_empty() {
    let sound = MockSound::default();
    assert!(alert_new_needs_me(true, &["pr-1", "pr-2", "pr-3"], &sound));
    assert_eq!(*sound.plays.borrow(), 1);
    assert!(!alert_new_needs_me(false, &["pr-4"], &sound));
    assert!(!alert_new_needs_me::<&str>(true, &[], &sound));
    assert_eq!(*sound.plays.borrow(), 1);
}

#[test]
fn clause_2_quick_action_on_a_notification_runs_its_action() {
    for action in QuickAction::ALL {
        let port = MockActions::default();
        assert_eq!(run_quick_action(action.id(), "pr-9", &port), Ok(action));
        assert_eq!(
            *port.calls.borrow(),
            vec![(action.id().to_string(), "pr-9".to_string())]
        );
    }
}

#[test]
fn clause_2_unknown_or_failing_quick_action_reports_an_error() {
    let port = MockActions::default();
    assert_eq!(
        run_quick_action("delete", "pr-9", &port),
        Err(QuickActionError::UnknownAction)
    );
    assert!(port.calls.borrow().is_empty());
    let failing = MockActions {
        fail: true,
        ..Default::default()
    };
    assert_eq!(
        run_quick_action("mark_done", "pr-9", &failing),
        Err(QuickActionError::Failed("db down".into()))
    );
}

// --- The app's call paths: the sync runner's sink plays the alert for a real
// NEEDS_ME row from SQLite, and a reported notification action runs its
// quick action against the database. ---

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri_specta::Event;

use super::notify_sound::{
    AlertNotifier, DbQuickActions, EXTRA_PR_ID, SOUND_KEY, SoundSink, TAP, UrlOpener,
    on_notification_action, set_sound_alerts_with, sound_alerts_enabled,
};
use crate::db::Db;
use crate::db::discovery::{DiscoveryBatch, PrRow, RepoRow};
use crate::events::{EventSink, SyncDone, SyncPhase, SyncProgress};

const REPO: &str = "R_kgDOSoundCmd";

#[derive(Default)]
struct MockAlert(Mutex<Vec<(String, String, String)>>);

impl MockAlert {
    fn shown(&self) -> Vec<(String, String, String)> {
        self.0.lock().unwrap().clone()
    }
}

impl AlertNotifier for MockAlert {
    fn show_alert(&self, title: &str, body: &str, pr_id: &str) {
        self.0
            .lock()
            .unwrap()
            .push((title.into(), body.into(), pr_id.into()));
    }
}

#[derive(Default)]
struct Events(Mutex<Vec<String>>);

impl EventSink for Events {
    fn emit<E: Event + Serialize + Clone>(&self, _event: &E) {
        self.0.lock().unwrap().push(E::NAME.to_string());
    }
}

#[derive(Default)]
struct MockOpener(Mutex<Vec<String>>);

impl UrlOpener for MockOpener {
    fn open_url(&self, url: &str) -> Result<(), String> {
        self.0.lock().unwrap().push(url.into());
        Ok(())
    }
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
    let dir = std::env::temp_dir().join(format!("octoloco-n14-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = Arc::new(Db::open(&dir.join("t.db")).unwrap());
    db.write(|c| {
        c.execute("INSERT INTO account (id, login) VALUES (1, 'me')", [])?;
        c.execute(
            "INSERT INTO org (id, account_id, login, enabled) VALUES (1, 1, 'acme', 1)",
            [],
        )?;
        Ok(())
    })
    .unwrap();
    TempDb { db, dir }
}

fn node(n: i64) -> String {
    format!("PR_kwDOSound{n:04}")
}

fn pr(n: i64) -> PrRow {
    PrRow {
        node_id: node(n),
        repo_node_id: REPO.into(),
        number: n,
        title: format!("Sound {n}"),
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
        remote_updated_at: format!("2026-11-0{n}T10:00:00Z"),
        closed_at: None,
        merged_at: None,
        participants: vec![],
        labels: vec![],
    }
}

/// Stores PRs `ns` as Needs-me, as a sync does.
fn store_needs_me(db: &Db, ns: &[i64]) {
    let batch = DiscoveryBatch {
        repos: vec![RepoRow {
            node_id: REPO.into(),
            name: "widgets".into(),
            full_name: "acme/widgets".into(),
            default_branch: None,
            is_archived: false,
        }],
        prs: ns.iter().map(|n| pr(*n)).collect(),
    };
    db.upsert_discovery(1, &batch).unwrap();
    db.write(|c| {
        for n in ns {
            c.execute(
                "INSERT OR REPLACE INTO pr_derived
                   (pr_id, my_role, bucket, reason, urgency, computed_at)
                 VALUES (?1, 'REVIEWER', 'NEEDS_ME', 'REVIEW_REQUESTED', ?2,
                         '2026-11-05T00:00:00Z')",
                rusqlite::params![node(*n), n * 10],
            )?;
        }
        Ok(())
    })
    .unwrap();
}

fn done() -> SyncDone {
    SyncDone {
        ok: true,
        started_at: "2026-11-20T10:00:00Z".into(),
        finished_at: "2026-11-20T10:00:05Z".into(),
        error: None,
        orgs: vec![],
        detail_prs: 0,
        detail_error: None,
        sweep_ran: false,
        sweep_closed: 0,
        sweep_unverifiable: 0,
        sweep_error: None,
    }
}

fn local_state(db: &Db, n: i64) -> (String, bool) {
    db.read(|c| {
        Ok(c.query_row(
            "SELECT disposition, pinned FROM pr_local_state WHERE pr_id = ?1",
            [node(n)],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)),
        )?)
    })
    .unwrap()
}

#[test]
fn clause_1_sync_runner_sink_plays_the_alert_for_a_real_new_needs_me_item() {
    let t = temp_db("sink");
    // PR 1 was Needs-me before the app opened: seeded, never alerts.
    store_needs_me(&t.db, &[1]);
    let alert = Arc::new(MockAlert::default());
    let sink = SoundSink::new(Events::default(), Arc::clone(&t.db), alert.clone());
    assert!(!sound_alerts_enabled(&t.db), "sound alerts default to off");
    set_sound_alerts_with(&t.db, true).unwrap();
    assert!(sound_alerts_enabled(&t.db));

    // A sync stores PR 2 as Needs-me; progress alone plays nothing.
    store_needs_me(&t.db, &[1, 2]);
    sink.emit(&SyncProgress {
        phase: SyncPhase::Discovery,
        org: "acme".into(),
        done: 1,
        total: 1,
        prs: 2,
        failed: 0,
        error: None,
    });
    assert!(alert.shown().is_empty());

    // sync://done: alert_new_needs_me plays one alert for the new item.
    sink.emit(&done());
    assert_eq!(
        alert.shown(),
        [(
            "Octoloco: a PR needs you".to_string(),
            "acme/widgets#2 Sound 2".to_string(),
            node(2)
        )]
    );

    // The same rows on the next sync are not new: silent.
    sink.emit(&done());
    assert_eq!(alert.shown().len(), 1);

    // Sound alerts off: a new item stays silent.
    t.db.write(|c| {
        c.execute(
            "UPDATE setting SET value = 'false' WHERE key = ?1",
            [SOUND_KEY],
        )?;
        Ok(())
    })
    .unwrap();
    store_needs_me(&t.db, &[1, 2, 3]);
    sink.emit(&done());
    assert_eq!(alert.shown().len(), 1);
    assert_eq!(
        sink.inner.0.lock().unwrap().len(),
        4,
        "events still forwarded"
    );
}

#[test]
fn clause_1_the_app_wires_the_sound_sink_with_the_live_plugin_port() {
    let lib = include_str!("../lib.rs");
    assert!(lib.contains(".plugin(tauri_plugin_notification::init())"));
    let start = &lib[lib.find("fn start_sync(").expect("start_sync")..];
    let sink = &start[start
        .find("sink: commands::tray::TrayRefreshSink {")
        .expect("runner sink")..];
    assert!(sink.contains("inner: commands::notify_sound::SoundSink::new("));
    assert!(sink.contains("commands::notify_sound::PluginAlert(app.handle().clone())"));
    assert!(lib.contains("commands::notify_sound::get_sound_alerts"));
    assert!(lib.contains("commands::notify_sound::set_sound_alerts"));
    let caps = include_str!("../../capabilities/default.json");
    assert!(caps.contains("\"notification:default\""));
}

#[test]
fn clause_2_a_notification_action_runs_its_quick_action_on_the_pr() {
    let t = temp_db("actions");
    store_needs_me(&t.db, &[4]);
    let port = DbQuickActions {
        db: Arc::clone(&t.db),
        opener: MockOpener::default(),
    };
    let pr = node(4);

    // Mark done from the notification: the PR is DONE in SQLite.
    assert_eq!(
        on_notification_action("mark_done", Some(&pr), &port),
        Some(Ok(QuickAction::MarkDone))
    );
    assert_eq!(local_state(&t.db, 4).0, "DONE");

    // Pin from the notification: the PR is pinned.
    assert_eq!(
        on_notification_action("pin", Some(&pr), &port),
        Some(Ok(QuickAction::Pin))
    );
    assert!(local_state(&t.db, 4).1);

    // Open, and a click on the body, open the PR's URL.
    assert_eq!(
        on_notification_action("open", Some(&pr), &port),
        Some(Ok(QuickAction::Open))
    );
    assert_eq!(
        on_notification_action(TAP, Some(&pr), &port),
        Some(Ok(QuickAction::Open))
    );
    assert_eq!(
        *port.opener.0.lock().unwrap(),
        vec!["https://github.com/acme/widgets/pull/4".to_string(); 2]
    );

    // No PR id on the notification: nothing runs.
    assert_eq!(on_notification_action("pin", None, &port), None);
}

#[test]
fn clause_2_the_app_registers_the_action_handler_and_the_alert_carries_the_pr() {
    let lib = include_str!("../lib.rs");
    let start = &lib[lib.find("fn start_sync(").expect("start_sync")..];
    assert!(start.contains(
        "commands::notify_sound::register_quick_actions(app.handle(), Arc::clone(&db))?;"
    ));
    let module = include_str!("notify_sound.rs");
    assert!(module.contains(".action_type_id(ACTION_TYPE)"));
    assert!(module.contains(".extra(EXTRA_PR_ID, pr_id)"));
    assert!(module.contains(".on_action(move |performed|"));
    assert_eq!(EXTRA_PR_ID, "pr_id");
}
