//! Tray icon and native menu: the needs-you state in the tooltip and the
//! top five Needs-me PRs as menu entries (a native menu, not a webview
//! popover).
//!
//! * [`tray_model`] is pure: inbox counts and Needs-me rows in, icon,
//!   tooltip and at most [`MAX_ENTRIES`] entries (by urgency) out.
//! * [`TrayPort`] is the one seam to the platform tray; the app's is
//!   [`TauriTray`], tests use a mock.
//! * [`init_tray`] shows the first model (startup, from `lib.rs`), and
//!   [`TrayRefreshSink`] wraps the sync runner's event sink so every
//!   `sync://done` refreshes the tray from SQLite.
//!
//! Icons are the design assets from `design/logo/tray/dark-panel/png/`
//! (`DESIGN.md` 3b): `tray-zero` (idle) and `tray-needs-dot` (attention;
//! the count goes in the tooltip), copied unchanged to `icons/tray/`.

use std::sync::Arc;

use serde::Serialize;
use tauri::Manager;
use tauri_specta::Event;

use super::inbox::{Bucket, InboxRow, InboxTally, inbox_counts_with, inbox_list_with};
use crate::db::Db;
use crate::events::{EventSink, SyncDone};

/// Most PRs listed in the tray menu.
pub const MAX_ENTRIES: usize = 5;
/// Longest menu entry label, in characters.
pub const MAX_LABEL_CHARS: usize = 60;
/// Menu id prefix of a PR entry; the rest is the PR's node id.
pub const PR_ITEM_PREFIX: &str = "pr:";
/// Menu id that opens the main window.
pub const OPEN_ITEM: &str = "open";
/// Menu id that quits the app.
pub const QUIT_ITEM: &str = "quit";
/// Event the webview gets when a PR entry is clicked (payload: node id).
pub const OPEN_PR_EVENT: &str = "tray://open-pr";

/// Idle icon: nothing needs me (ring + check).
pub const IDLE_ICON: &[u8] = include_bytes!("../../icons/tray/tray-zero-32.png");
/// Attention icon: at least one Needs-me PR (ring + filled dot).
pub const ATTENTION_ICON: &[u8] = include_bytes!("../../icons/tray/tray-needs-dot-32.png");

/// Which tray icon to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayIconKind {
    Idle,
    Attention,
}

impl TrayIconKind {
    /// The PNG bytes for this state.
    pub fn png(self) -> &'static [u8] {
        match self {
            Self::Idle => IDLE_ICON,
            Self::Attention => ATTENTION_ICON,
        }
    }
}

/// One PR in the tray menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayEntry {
    pub pr_id: String,
    pub label: String,
}

impl TrayEntry {
    /// The menu item id: [`PR_ITEM_PREFIX`] + node id.
    pub fn menu_id(&self) -> String {
        format!("{PR_ITEM_PREFIX}{}", self.pr_id)
    }
}

/// What the tray shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayModel {
    pub icon: TrayIconKind,
    pub tooltip: String,
    pub entries: Vec<TrayEntry>,
}

/// The tray when nothing is known or nothing needs me.
pub fn idle_model() -> TrayModel {
    TrayModel {
        icon: TrayIconKind::Idle,
        tooltip: "Octoloco: nothing needs you".into(),
        entries: Vec::new(),
    }
}

fn label(r: &InboxRow) -> String {
    let full = format!("{}#{} {}", r.repo_full_name, r.number, r.title);
    if full.chars().count() <= MAX_LABEL_CHARS {
        return full;
    }
    let cut: String = full.chars().take(MAX_LABEL_CHARS - 1).collect();
    format!("{}…", cut.trim_end())
}

/// The Needs-me `rows`, most urgent first (then most recently updated).
pub fn top_needs_me(rows: &[InboxRow]) -> Vec<&InboxRow> {
    let mut top: Vec<&InboxRow> = rows.iter().filter(|r| r.bucket == "NEEDS_ME").collect();
    top.sort_by(|a, b| {
        b.urgency
            .cmp(&a.urgency)
            .then_with(|| b.remote_updated_at.cmp(&a.remote_updated_at))
            .then_with(|| a.node_id.cmp(&b.node_id))
    });
    top
}

/// The tray for `counts` and the Needs-me `rows`: the count in the tooltip
/// and at most [`MAX_ENTRIES`] entries, most urgent first (then most
/// recently updated). Zero Needs-me is the idle icon with no entries.
pub fn tray_model(counts: &InboxTally, rows: &[InboxRow]) -> TrayModel {
    let n = counts.needs_me;
    if n == 0 {
        return idle_model();
    }
    let top = top_needs_me(rows);
    TrayModel {
        icon: TrayIconKind::Attention,
        tooltip: if n == 1 {
            "Octoloco: 1 PR needs you".into()
        } else {
            format!("Octoloco: {n} PRs need you")
        },
        entries: top
            .into_iter()
            .take(MAX_ENTRIES)
            .map(|r| TrayEntry {
                pr_id: r.node_id.clone(),
                label: label(r),
            })
            .collect(),
    }
}

/// The tray model from SQLite; idle when the inbox cannot be read yet
/// (e.g. no viewer stored before the first sync).
pub fn model_from_db(db: &Db) -> TrayModel {
    match (
        inbox_counts_with(db),
        inbox_list_with(db, Bucket::NeedsMe, None),
    ) {
        (Ok(c), Ok(rows)) => tray_model(&c, &rows),
        _ => idle_model(),
    }
}

/// The platform tray, as the model needs it.
pub trait TrayPort: Send + Sync {
    /// Shows `model`: icon, tooltip and menu entries.
    fn show(&self, model: &TrayModel);
}

/// Reads the inbox and shows it on `port`.
pub fn refresh_tray(db: &Db, port: &dyn TrayPort) {
    port.show(&model_from_db(db));
}

/// The startup step: shows the first model on `port` and hands it back for
/// the sync sink.
pub fn init_tray(db: &Db, port: Arc<dyn TrayPort>) -> Arc<dyn TrayPort> {
    refresh_tray(db, port.as_ref());
    port
}

/// The sync runner's event sink: forwards every event to `inner`, and
/// after `sync://done` refreshes the tray from SQLite.
pub struct TrayRefreshSink<S> {
    pub inner: S,
    pub db: Arc<Db>,
    pub tray: Arc<dyn TrayPort>,
}

impl<S: EventSink> EventSink for TrayRefreshSink<S> {
    fn emit<E: Event + Serialize + Clone>(&self, event: &E) {
        self.inner.emit(event);
        if E::NAME == SyncDone::NAME {
            refresh_tray(&self.db, self.tray.as_ref());
        }
    }
}

/// The app's tray: a Tauri tray icon with a native menu.
pub struct TauriTray {
    app: tauri::AppHandle,
    tray: tauri::tray::TrayIcon,
}

impl TauriTray {
    fn menu(&self, model: &TrayModel) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
        use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
        let menu = Menu::new(&self.app)?;
        if model.entries.is_empty() {
            menu.append(&MenuItem::with_id(
                &self.app,
                "none",
                "Nothing needs you",
                false,
                None::<&str>,
            )?)?;
        }
        for e in &model.entries {
            menu.append(&MenuItem::with_id(
                &self.app,
                e.menu_id(),
                &e.label,
                true,
                None::<&str>,
            )?)?;
        }
        menu.append(&PredefinedMenuItem::separator(&self.app)?)?;
        menu.append(&MenuItem::with_id(
            &self.app,
            OPEN_ITEM,
            "Open Octoloco",
            true,
            None::<&str>,
        )?)?;
        menu.append(&MenuItem::with_id(
            &self.app,
            QUIT_ITEM,
            "Quit",
            true,
            None::<&str>,
        )?)?;
        Ok(menu)
    }

    fn try_show(&self, model: &TrayModel) -> tauri::Result<()> {
        let icon = tauri::image::Image::from_bytes(model.icon.png())?;
        self.tray.set_icon(Some(icon))?;
        self.tray.set_tooltip(Some(&model.tooltip))?;
        self.tray.set_menu(Some(self.menu(model)?))?;
        Ok(())
    }
}

impl TrayPort for TauriTray {
    fn show(&self, model: &TrayModel) {
        // A tray failure must never fail startup or a sync.
        let _ = self.try_show(model);
    }
}

/// Shows and focuses the main window.
fn focus_main(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// What a menu click does: a PR entry opens the window focused on that PR
/// (the webview gets [`OPEN_PR_EVENT`] with the node id).
fn on_menu(app: &tauri::AppHandle, id: &str) {
    use tauri::Emitter;
    if let Some(pr) = id.strip_prefix(PR_ITEM_PREFIX) {
        focus_main(app);
        let _ = app.emit(OPEN_PR_EVENT, pr.to_string());
    } else if id == OPEN_ITEM {
        focus_main(app);
    } else if id == QUIT_ITEM {
        app.exit(0);
    }
}

/// Builds the app's tray icon and shows the first model (startup).
pub fn start_tray(app: &tauri::App, db: &Db) -> tauri::Result<Arc<dyn TrayPort>> {
    let tray = tauri::tray::TrayIconBuilder::with_id("main")
        .icon(tauri::image::Image::from_bytes(IDLE_ICON)?)
        .tooltip(idle_model().tooltip)
        // N9: a left click opens the popover window; the menu stays on right click.
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let tauri::tray::TrayIconEvent::Click {
                button: tauri::tray::MouseButton::Left,
                button_state: tauri::tray::MouseButtonState::Up,
                ..
            } = event
            {
                super::tray_popover::on_tray_click(&super::tray_popover::TauriPopover {
                    app: tray.app_handle().clone(),
                });
            }
        })
        .on_menu_event(|app, event| on_menu(app, event.id().as_ref()))
        .build(app)?;
    let port: Arc<dyn TrayPort> = Arc::new(TauriTray {
        app: app.handle().clone(),
        tray,
    });
    Ok(init_tray(db, port))
}

#[cfg(test)]
#[path = "tray_tests.rs"]
mod tray_tests;
