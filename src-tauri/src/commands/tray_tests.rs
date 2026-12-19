//! #125: the pure tray model (tooltip count, at most five entries by
//! urgency, idle vs attention icon), and the tray built at startup from
//! `lib.rs` and refreshed after `sync://done`, shown with a mock tray.

use super::*;
use crate::db::discovery::{DiscoveryBatch, PrRow, RepoRow};
use crate::events::{SyncPhase, SyncProgress};
use std::path::PathBuf;
use std::sync::Mutex;

fn row(n: u32, urgency: i32, updated: &str) -> InboxRow {
    InboxRow {
        node_id: format!("PR_kwDOTray{n:04}"),
        repo_id: 1,
        number: n,
        title: format!("PR {n}"),
        url: format!("https://github.com/acme/widgets/pull/{n}"),
        author_login: Some("alice".into()),
        is_draft: false,
        my_role: "REVIEWER".into(),
        bucket: "NEEDS_ME".into(),
        reason: "REVIEW_REQUESTED".into(),
        urgency,
        is_stale: false,
        pinned: false,
        disposition: "INBOX".into(),
        remote_updated_at: updated.into(),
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

fn tally(needs_me: u32) -> InboxTally {
    InboxTally {
        needs_me,
        ..InboxTally::default()
    }
}

// --- clause 1: tooltip with the count and at most five entries ordered by urgency ---

#[test]
fn tray_model_has_the_count_and_the_top_five_by_urgency() {
    // Seven rows, pinned-first order as the inbox gives them, not urgency.
    let rows = vec![
        row(1, 10, "2026-11-01T00:00:00Z"),
        row(2, 100, "2026-11-01T00:00:00Z"),
        row(3, 50, "2026-11-03T00:00:00Z"),
        row(4, 50, "2026-11-04T00:00:00Z"),
        row(5, 0, "2026-11-09T00:00:00Z"),
        row(6, 80, "2026-11-01T00:00:00Z"),
        row(7, 20, "2026-11-01T00:00:00Z"),
    ];
    let m = tray_model(&tally(7), &rows);
    assert_eq!(m.tooltip, "Octoloco: 7 PRs need you");
    let nums: Vec<_> = m.entries.iter().map(|e| e.label.as_str()).collect();
    // Urgency first; equal urgency: most recently updated first.
    assert_eq!(
        nums,
        [
            "acme/widgets#2 PR 2",
            "acme/widgets#6 PR 6",
            "acme/widgets#4 PR 4",
            "acme/widgets#3 PR 3",
            "acme/widgets#7 PR 7",
        ]
    );
    assert_eq!(m.entries.len(), MAX_ENTRIES);
    assert_eq!(m.entries[0].pr_id, "PR_kwDOTray0002");
    assert_eq!(m.entries[0].menu_id(), "pr:PR_kwDOTray0002");
}

#[test]
fn tray_model_singular_count_fewer_entries_and_long_titles() {
    let mut r = row(9, 5, "2026-11-01T00:00:00Z");
    r.title = "A very long pull request title that keeps going and going and going".into();
    let m = tray_model(&tally(1), &[r]);
    assert_eq!(m.tooltip, "Octoloco: 1 PR needs you");
    assert_eq!(m.entries.len(), 1);
    let label = &m.entries[0].label;
    assert!(label.chars().count() <= MAX_LABEL_CHARS, "{label}");
    assert!(label.starts_with("acme/widgets#9 A very long") && label.ends_with('…'));
    // Waiting rows never become entries.
    let mut w = row(10, 999, "2026-11-01T00:00:00Z");
    w.bucket = "WAITING".into();
    let m = tray_model(&tally(1), &[w, row(11, 1, "2026-11-01T00:00:00Z")]);
    assert_eq!(m.entries.len(), 1);
    assert_eq!(m.entries[0].pr_id, "PR_kwDOTray0011");
}

// --- clause 2: zero Needs-me is the idle icon with no entries; some is the attention icon ---

#[test]
fn zero_needs_me_is_idle_with_no_entries_and_some_is_attention() {
    let idle = tray_model(&tally(0), &[]);
    assert_eq!(idle.icon, TrayIconKind::Idle);
    assert!(idle.entries.is_empty());
    assert_eq!(idle.tooltip, "Octoloco: nothing needs you");
    // Stale rows with a zero count still show idle and nothing.
    let stale = tray_model(&tally(0), &[row(1, 100, "2026-11-01T00:00:00Z")]);
    assert_eq!(stale, idle);
    let some = tray_model(&tally(2), &[row(1, 1, "2026-11-01T00:00:00Z")]);
    assert_eq!(some.icon, TrayIconKind::Attention);
    // The icons are the design assets, as valid PNGs, and differ.
    let png = b"\x89PNG\r\n\x1a\n";
    assert!(TrayIconKind::Idle.png().starts_with(png));
    assert!(TrayIconKind::Attention.png().starts_with(png));
    assert_ne!(TrayIconKind::Idle.png(), TrayIconKind::Attention.png());
    let design =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../design/logo/tray/dark-panel/png");
    assert_eq!(
        std::fs::read(design.join("tray-zero-32.png")).unwrap(),
        IDLE_ICON
    );
    assert_eq!(
        std::fs::read(design.join("tray-needs-dot-32.png")).unwrap(),
        ATTENTION_ICON
    );
}

// --- clause 3: built from the model at startup in lib.rs, refreshed after a sync, with a mock tray ---

#[derive(Default)]
struct MockTray(Mutex<Vec<TrayModel>>);

impl TrayPort for MockTray {
    fn show(&self, model: &TrayModel) {
        self.0.lock().unwrap().push(model.clone());
    }
}

impl MockTray {
    fn shown(&self) -> Vec<TrayModel> {
        self.0.lock().unwrap().clone()
    }
}

#[derive(Default)]
struct RecordingSink(Mutex<Vec<String>>);

impl EventSink for RecordingSink {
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

const REPO: &str = "R_kgDOTrayCmd";

fn temp_db(tag: &str) -> TempDb {
    let dir = std::env::temp_dir().join(format!("octoloco-a125-{tag}-{}", std::process::id()));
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
        node_id: format!("PR_kwDOTrayDb{n:04}"),
        repo_node_id: REPO.into(),
        number: n,
        title: format!("Stored {n}"),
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

/// Stores PRs `ns` as Needs-me with urgency `10 * n`.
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
                rusqlite::params![format!("PR_kwDOTrayDb{n:04}"), n * 10],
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

#[test]
fn startup_shows_the_model_from_sqlite_on_the_tray() {
    let t = temp_db("startup");
    // No viewer synced yet: idle, never an error.
    let mock = Arc::new(MockTray::default());
    let empty = temp_db("startup-empty");
    empty
        .db
        .write(|c| {
            c.execute("DELETE FROM account", [])?;
            Ok(())
        })
        .unwrap();
    init_tray(&empty.db, mock.clone());
    assert_eq!(mock.shown(), [idle_model()]);

    store_needs_me(&t.db, &[1, 2]);
    let mock = Arc::new(MockTray::default());
    let port = init_tray(&t.db, mock.clone());
    let shown = mock.shown();
    assert_eq!(shown.len(), 1, "startup shows the model once");
    assert_eq!(shown[0].icon, TrayIconKind::Attention);
    assert_eq!(shown[0].tooltip, "Octoloco: 2 PRs need you");
    let ids: Vec<_> = shown[0].entries.iter().map(|e| e.pr_id.as_str()).collect();
    assert_eq!(ids, ["PR_kwDOTrayDb0002", "PR_kwDOTrayDb0001"]);
    // The handle returned is the one the sync sink gets.
    port.show(&idle_model());
    assert_eq!(mock.shown().len(), 2);

    // lib.rs: start_sync builds the tray at startup and gives it to the
    // runner's sink, which is this crate's TrayRefreshSink.
    let lib = include_str!("../lib.rs");
    let start = &lib[lib.find("fn start_sync(").expect("start_sync")..];
    let tray_at = start
        .find("let tray = commands::tray::start_tray(app, &db)?;")
        .expect("start_sync must build the tray");
    let sink_at = start
        .find("sink: commands::tray::TrayRefreshSink {")
        .expect("the runner's sink must refresh the tray");
    assert!(tray_at < sink_at);
    assert!(start[sink_at..].contains("tray,"));
    let triggers = include_str!("triggers.rs");
    assert!(
        triggers
            .contains(
                "pub sink: crate::commands::tray::TrayRefreshSink<\n        crate::commands::notify_sound::SoundSink<\n            crate::commands::notify::NotifySink<TauriSink<tauri::Wry>>,\n        >,\n    >,"
            )
    );
    assert!(lib.contains("start_sync(app)?;"));
}

#[test]
fn sync_done_refreshes_the_tray_and_other_events_do_not() {
    let t = temp_db("refresh");
    let mock = Arc::new(MockTray::default());
    let sink = TrayRefreshSink {
        inner: RecordingSink::default(),
        db: Arc::clone(&t.db),
        tray: init_tray(&t.db, mock.clone()),
    };
    assert_eq!(mock.shown(), [idle_model()]);

    // A sync stores three Needs-me PRs; progress alone does not refresh.
    store_needs_me(&t.db, &[1, 2, 3]);
    sink.emit(&SyncProgress {
        phase: SyncPhase::Discovery,
        org: "acme".into(),
        done: 1,
        total: 1,
        prs: 3,
        failed: 0,
        error: None,
    });
    assert_eq!(mock.shown().len(), 1);
    sink.emit(&done());
    let shown = mock.shown();
    assert_eq!(shown.len(), 2, "sync://done refreshes once");
    assert_eq!(shown[1].tooltip, "Octoloco: 3 PRs need you");
    assert_eq!(shown[1].icon, TrayIconKind::Attention);
    assert_eq!(shown[1].entries[0].pr_id, "PR_kwDOTrayDb0003");
    // Every event still reaches the inner (Tauri) sink, in order.
    assert_eq!(
        *sink.inner.0.lock().unwrap(),
        ["sync://progress", "sync://done"]
    );

    // Back to zero after the next sync: idle with no entries.
    t.db.write(|c| {
        c.execute("UPDATE pr_derived SET bucket = 'WAITING'", [])?;
        Ok(())
    })
    .unwrap();
    sink.emit(&done());
    assert_eq!(mock.shown().last().unwrap(), &idle_model());
}

// --- DESIGN.md 3b: the count and the status ride on the model ---

#[test]
fn the_model_carries_the_count_and_a_status_that_changes_the_tooltip() {
    let m = tray_model(&tally(3), &[row(1, 1, "2026-11-01T00:00:00Z")]);
    assert_eq!((m.count, m.status), (3, TrayStatus::Ok));
    assert_eq!(idle_model().count, 0);
    let off = with_status(m.clone(), TrayStatus::Offline);
    assert_eq!(off.status, TrayStatus::Offline);
    assert!(off.tooltip.contains("offline") && off.tooltip.contains("3 PRs"));
    let err = with_status(m, TrayStatus::Error);
    assert_eq!(err.tooltip, "Octoloco: gh is not signed in");
    assert_eq!(
        err.count, 3,
        "the count is kept; the icon shows the error instead"
    );
}

#[test]
fn the_stored_gh_check_decides_the_status() {
    use crate::db::gh_status::GhStatusRow;
    let t = temp_db("status");
    assert_eq!(status_from_db(&t.db), TrayStatus::Ok, "no check stored yet");
    let row = |installed: bool, authenticated: bool, code: Option<&str>| GhStatusRow {
        installed,
        authenticated,
        user_login: None,
        scopes: Vec::new(),
        has_read_org: false,
        rate_limits: Vec::new(),
        checked_at: "2026-11-01T00:00:00Z".into(),
        error_code: code.map(str::to_string),
    };
    t.db.store_gh_status(&row(true, true, None)).unwrap();
    assert_eq!(status_from_db(&t.db), TrayStatus::Ok);
    t.db.store_gh_status(&row(false, false, Some("NotAuthenticated")))
        .unwrap();
    assert_eq!(status_from_db(&t.db), TrayStatus::Error);
    t.db.store_gh_status(&row(false, false, Some("GhMissing")))
        .unwrap();
    assert_eq!(status_from_db(&t.db), TrayStatus::Error);
    t.db.store_gh_status(&row(false, false, Some("Network")))
        .unwrap();
    assert_eq!(status_from_db(&t.db), TrayStatus::Offline);
}

#[test]
fn a_run_starts_the_sync_loop_on_progress_and_stops_it_on_done() {
    #[derive(Default)]
    struct SyncMock(Mutex<Vec<String>>);
    impl TrayPort for SyncMock {
        fn show(&self, _: &TrayModel) {
            self.0.lock().unwrap().push("show".into());
        }
        fn set_syncing(&self, on: bool) {
            self.0.lock().unwrap().push(format!("syncing:{on}"));
        }
    }
    let t = temp_db("syncloop");
    let tray = Arc::new(SyncMock::default());
    let sink = TrayRefreshSink {
        inner: RecordingSink::default(),
        db: Arc::clone(&t.db),
        tray: tray.clone() as Arc<dyn TrayPort>,
    };
    sink.emit(&SyncProgress {
        phase: SyncPhase::Discovery,
        org: "acme".into(),
        done: 1,
        total: 1,
        prs: 3,
        failed: 0,
        error: None,
    });
    sink.emit(&done());
    assert_eq!(
        *tray.0.lock().unwrap(),
        vec!["syncing:true", "syncing:false", "show"]
    );
}
