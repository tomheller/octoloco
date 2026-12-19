//! N10: native notifications for new Needs-me PRs. The sync runner's sink
//! calls the notifier once for each new Needs-me item, and the notifier
//! shows it through the registered notification plugin (a mock port here).

use super::super::notify_quiet::{QuietHours, set_notify_reasons_with, set_quiet_hours_with};
use super::*;
use crate::db::discovery::{DiscoveryBatch, PrRow, RepoRow};
use crate::events::{SyncPhase, SyncProgress};
use std::path::PathBuf;

const REPO: &str = "R_kgDONotifyCmd";

#[derive(Default)]
struct MockPort(Mutex<Vec<(String, String)>>);

impl MockPort {
    fn shown(&self) -> Vec<(String, String)> {
        self.0.lock().unwrap().clone()
    }
}

impl NotifyPort for MockPort {
    fn show(&self, title: &str, body: &str) {
        self.0
            .lock()
            .unwrap()
            .push((title.to_string(), body.to_string()));
    }
}

#[derive(Default)]
struct NoEvents(Mutex<Vec<String>>);

impl EventSink for NoEvents {
    fn emit<E: Event + Serialize + Clone>(&self, _event: &E) {
        self.0.lock().unwrap().push(E::NAME.to_string());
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
    let dir = std::env::temp_dir().join(format!("octoloco-n10-{tag}-{}", std::process::id()));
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

fn pr(n: i64) -> PrRow {
    PrRow {
        node_id: format!("PR_kwDONotify{n:04}"),
        repo_node_id: REPO.into(),
        number: n,
        title: format!("Notify {n}"),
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

/// Stores PRs `ns` as Needs-me.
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
                rusqlite::params![format!("PR_kwDONotify{n:04}"), n * 10],
            )?;
        }
        Ok(())
    })
    .unwrap();
}

fn row(n: u32) -> InboxRow {
    InboxRow {
        node_id: format!("PR_kwDONotifyRow{n:04}"),
        repo_id: 1,
        number: n,
        title: format!("Row {n}"),
        url: format!("https://github.com/acme/widgets/pull/{n}"),
        author_login: Some("alice".into()),
        is_draft: false,
        my_role: "REVIEWER".into(),
        bucket: "NEEDS_ME".into(),
        reason: "REVIEW_REQUESTED".into(),
        urgency: 10,
        is_stale: false,
        pinned: false,
        disposition: "INBOX".into(),
        remote_updated_at: "2026-11-05T10:00:00Z".into(),
        visible: true,
        repo_full_name: "acme/widgets".into(),
        ci_state: None,
        review_decision: None,
        additions: None,
        deletions: None,
        head_sha: None,
        last_viewed_sha: None,
        new_events_since_viewed: None,
        labels: vec![],
        est_min: None,
    }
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

fn notifier() -> (Arc<MockPort>, Notifier) {
    let port = Arc::new(MockPort::default());
    (Arc::clone(&port), Notifier::new(port))
}

// Clause 1: the sync runner calls the notifier once for each new NEEDS_ME item.
#[test]
fn clause_1_sync_runner_calls_the_notifier_once_for_each_new_needs_me_item() {
    let t = temp_db("once");
    let (port, n) = notifier();
    let sink = NotifySink {
        inner: NoEvents::default(),
        db: Arc::clone(&t.db),
        notifier: Arc::new(n),
    };
    // Enabled, and nothing is Needs-me yet.
    t.db.write(|c| {
        c.execute(
            "INSERT INTO setting (key, value) VALUES (?1, 'true')",
            [NOTIFY_KEY],
        )?;
        Ok(())
    })
    .unwrap();
    assert!(notify_enabled(&t.db));

    // Two Needs-me PRs arrive; progress alone is not a sync's end.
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
    assert!(port.shown().is_empty());

    sink.emit(&done());
    assert_eq!(port.shown().len(), 2, "one notification per new item");

    // The same items on the next sync are not new.
    sink.emit(&done());
    assert_eq!(port.shown().len(), 2);

    // One more item arrives: exactly one more notification.
    store_needs_me(&t.db, &[1, 2, 3]);
    sink.emit(&done());
    assert_eq!(port.shown().len(), 3);
    assert_eq!(
        sink.inner.0.lock().unwrap().len(),
        4,
        "events still forwarded"
    );
}

// Clause 2: the notifier shows a native notification through the registered plugin.
#[test]
fn clause_2_notifier_shows_a_native_notification_through_the_registered_plugin() {
    let (port, n) = notifier();
    n.notify(&row(7), Duration::ZERO);
    assert_eq!(
        port.shown(),
        [(
            "Octoloco: a PR needs you".to_string(),
            "acme/widgets#7 Row 7".to_string()
        )]
    );
}

#[test]
fn notifications_are_opt_in_and_off_by_default() {
    let t = temp_db("optin");
    assert!(!notify_enabled(&t.db), "off until the person opts in");

    let (port, n) = notifier();
    n.observe(&[row(1)], false, Duration::ZERO);
    assert!(port.shown().is_empty(), "disabled: nothing is shown");
    // Recorded as seen, so enabling later does not burst old items.
    n.observe(&[row(1)], true, Duration::from_secs(1));
    assert!(port.shown().is_empty());
}

#[test]
fn each_pr_notifies_once_even_across_syncs() {
    let (port, n) = notifier();
    n.observe(&[row(1), row(2)], true, Duration::ZERO);
    n.observe(&[row(1), row(2)], true, Duration::from_secs(120));
    n.observe(&[row(1)], true, Duration::from_secs(240));
    assert_eq!(port.shown().len(), 2);
}

#[test]
fn bursts_are_rate_limited_and_the_window_frees_slots() {
    let (port, n) = notifier();
    let rows: Vec<InboxRow> = (1..=5).map(row).collect();
    n.observe(&rows, true, Duration::from_secs(10));
    assert_eq!(
        port.shown().len(),
        RATE_MAX,
        "extra items in the burst are dropped"
    );

    // Dropped items are not replayed later.
    n.observe(&rows, true, Duration::from_secs(10) + RATE_WINDOW);
    assert_eq!(port.shown().len(), RATE_MAX);

    // A new item after the window shows again.
    n.observe(&[row(6)], true, Duration::from_secs(10) + RATE_WINDOW);
    assert_eq!(port.shown().len(), RATE_MAX + 1);
}

#[test]
fn startup_rows_are_seeded_and_do_not_notify() {
    let t = temp_db("seed");
    store_needs_me(&t.db, &[1, 2]);
    t.db.write(|c| {
        c.execute(
            "INSERT INTO setting (key, value) VALUES (?1, 'true')",
            [NOTIFY_KEY],
        )?;
        Ok(())
    })
    .unwrap();
    let (port, n) = notifier();
    let sink = NotifySink::new(NoEvents::default(), Arc::clone(&t.db), Arc::new(n));
    sink.emit(&done());
    assert!(
        port.shown().is_empty(),
        "rows already Needs-me at startup are not new"
    );

    store_needs_me(&t.db, &[3]);
    sink.emit(&done());
    assert_eq!(port.shown().len(), 1);
    assert!(port.shown()[0].1.contains("acme/widgets#3"));
}

#[test]
fn the_setting_round_trips_through_the_setting_table() {
    let t = temp_db("setting");
    let db = &t.db;
    db.write(|c| {
        c.execute(
            "INSERT INTO setting (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![NOTIFY_KEY, serde_json::to_string(&true)?],
        )?;
        Ok(())
    })
    .unwrap();
    assert!(notify_enabled(db));
    db.write(|c| {
        c.execute(
            "UPDATE setting SET value = 'false' WHERE key = ?1",
            [NOTIFY_KEY],
        )?;
        Ok(())
    })
    .unwrap();
    assert!(!notify_enabled(db));
}

#[test]
fn the_plugin_is_registered_and_the_sink_is_in_the_runner() {
    let lib = include_str!("../lib.rs");
    assert!(lib.contains(".plugin(tauri_plugin_notification::init())"));
    assert!(lib.contains("commands::notify::get_notifications_enabled"));
    assert!(lib.contains("commands::notify::set_notifications_enabled"));
    assert!(lib.contains("commands::notify::NotifySink::new("));
    let caps = include_str!("../../capabilities/default.json");
    assert!(caps.contains("\"notification:default\""));
    let cargo = include_str!("../../Cargo.toml");
    assert!(cargo.contains("tauri-plugin-notification"));
}

#[test]
fn set_notifications_enabled_persists_and_get_returns_it() {
    let t = temp_db("toggle");
    assert!(!notify_enabled(&t.db), "defaults to off");
    set_notify_enabled(&t.db, true).unwrap();
    assert!(notify_enabled(&t.db));
    set_notify_enabled(&t.db, false).unwrap();
    assert!(!notify_enabled(&t.db));
}

// N20: the stored quiet hours suppress notifications inside the window.
#[test]
fn n14_policy_quiet_hours_suppress() {
    let t = temp_db("policy-quiet");
    set_quiet_hours_with(
        &t.db,
        Some(QuietHours {
            start_min: 22 * 60,
            end_min: 7 * 60,
        }),
    )
    .unwrap();
    let policy = load_policy(&t.db);

    let (port, n) = notifier();
    n.observe_with_policy(&[row(1)], true, Duration::ZERO, &policy, 23 * 60);
    assert!(port.shown().is_empty(), "inside quiet hours: nothing shown");

    // A row suppressed by quiet hours is not replayed after the window.
    n.observe_with_policy(&[row(1)], true, Duration::from_secs(1), &policy, 12 * 60);
    assert!(port.shown().is_empty());

    n.observe_with_policy(&[row(2)], true, Duration::from_secs(2), &policy, 12 * 60);
    assert_eq!(port.shown().len(), 1, "outside quiet hours: shown");
}

// N20: the stored reason filter lets only the listed reasons notify.
#[test]
fn n14_policy_reason_filter_applies() {
    let t = temp_db("policy-reason");
    set_notify_reasons_with(&t.db, vec!["REVIEW_REQUESTED".to_string()]).unwrap();
    let policy = load_policy(&t.db);

    let mut other = row(2);
    other.reason = "MENTIONED".into();
    let (port, n) = notifier();
    n.observe_with_policy(&[row(1), other], true, Duration::ZERO, &policy, 12 * 60);
    assert_eq!(
        port.shown(),
        [(
            "Octoloco: a PR needs you".to_string(),
            "acme/widgets#1 Row 1".to_string()
        )],
        "only the listed reason notifies"
    );
}
