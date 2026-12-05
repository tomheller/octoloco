//! #225 (N9): `tray_popover_view` returns the Needs-me count and the top five
//! rows; a tray click opens a window loading the tray view.

use super::*;
use crate::db::discovery::{DiscoveryBatch, PrRow, RepoRow};
use std::path::PathBuf;
use std::sync::Mutex;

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
    let dir = std::env::temp_dir().join(format!("octoloco-n9-{tag}-{}", std::process::id()));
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

// --- clause 1: the Needs-me count and the top five rows ---

#[test]
fn view_has_the_count_and_the_top_five_by_urgency() {
    let t = temp_db("view");
    store_needs_me(&t.db, &[1, 2, 3, 4, 5, 6, 7]);
    let v = tray_popover_view_with(&t.db).unwrap();
    assert_eq!(v.needs_me, 7);
    let ids: Vec<_> = v.rows.iter().map(|r| r.node_id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "PR_kwDOTrayDb0007",
            "PR_kwDOTrayDb0006",
            "PR_kwDOTrayDb0005",
            "PR_kwDOTrayDb0004",
            "PR_kwDOTrayDb0003",
        ]
    );
}

#[test]
fn view_with_fewer_rows_lists_them_all_and_none_is_zero() {
    let t = temp_db("few");
    let v = tray_popover_view_with(&t.db).unwrap();
    assert_eq!((v.needs_me, v.rows.len()), (0, 0));
    store_needs_me(&t.db, &[1, 2]);
    let v = tray_popover_view_with(&t.db).unwrap();
    assert_eq!((v.needs_me, v.rows.len()), (2, 2));
}

#[test]
fn view_without_a_viewer_is_an_error_code() {
    let t = temp_db("noviewer");
    t.db.write(|c| {
        c.execute("DELETE FROM account", [])?;
        Ok(())
    })
    .unwrap();
    assert_eq!(tray_popover_view_with(&t.db), Err(InboxError::MissingMe));
}

// --- clause 2: a tray click opens a window loading the tray view ---

#[derive(Default)]
struct MockPopover(Mutex<Vec<(String, String)>>);

impl PopoverPort for MockPopover {
    fn open(&self, label: &str, url: &str) {
        self.0.lock().unwrap().push((label.into(), url.into()));
    }
}

#[test]
fn a_tray_click_opens_the_tray_view_window() {
    let mock = MockPopover::default();
    on_tray_click(&mock);
    assert_eq!(
        *mock.0.lock().unwrap(),
        [("tray".to_string(), "index.html?view=tray".to_string())]
    );
}

#[test]
fn the_tray_icon_click_is_wired_to_the_popover_and_the_window_may_invoke() {
    let tray = include_str!("tray.rs");
    assert!(tray.contains("on_tray_icon_event"));
    assert!(tray.contains("tray_popover::on_tray_click"));
    assert!(tray.contains(".show_menu_on_left_click(false)"));
    let caps = include_str!("../../capabilities/default.json");
    assert!(caps.contains("\"tray\""));
    let lib = include_str!("../lib.rs");
    assert!(lib.contains("commands::tray_popover::tray_popover_view,"));
}

// --- #256: the tray window may show and focus the main window ---

/// The permission identifiers of `capabilities/default.json`, if it applies
/// to the tray window.
fn tray_capability_permissions() -> Vec<String> {
    let caps: serde_json::Value =
        serde_json::from_str(include_str!("../../capabilities/default.json")).unwrap();
    let windows = caps["windows"].as_array().unwrap();
    assert!(windows.iter().any(|w| w == POPOVER_LABEL), "tray window");
    caps["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p.as_str().map(str::to_string))
        .collect()
}

#[test]
fn tray_capability_grants_window_show() {
    assert!(tray_capability_permissions().contains(&"core:window:allow-show".to_string()));
}

#[test]
fn tray_capability_grants_window_set_focus() {
    assert!(tray_capability_permissions().contains(&"core:window:allow-set-focus".to_string()));
}
