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
//! Icons are the design assets (`DESIGN.md` 3b). [`TrayIconKind`] keeps the
//! base pair (`tray-zero`, `tray-needs-dot`, copied unchanged to
//! `icons/tray/`); [`tray_icons`] picks the real asset from the platform, the
//! OS theme, the count and the status (count badges, error, offline, the sync
//! loop, macOS templates with the count as title, the Windows overlay).

use std::sync::Arc;

use serde::Serialize;
use tauri::Manager;
use tauri_specta::Event;

use super::gh_status::get_gh_status_with;
use super::inbox::{Bucket, InboxRow, InboxTally, inbox_counts_with, inbox_list_with};
use super::tray_icons::{Panel, Platform, SYNC_FRAMES, TrayStatus, tray_asset, tray_title};
use crate::db::Db;
use crate::events::{EventSink, SyncDone, SyncProgress};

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
    /// Needs-me PRs: the badge, the macOS title and the dock label.
    pub count: u32,
    /// Offline or gh error; an error beats the count.
    pub status: TrayStatus,
}

/// The tray when nothing is known or nothing needs me.
pub fn idle_model() -> TrayModel {
    TrayModel {
        icon: TrayIconKind::Idle,
        tooltip: "Octoloco: nothing needs you".into(),
        entries: Vec::new(),
        count: 0,
        status: TrayStatus::Ok,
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
        count: n,
        status: TrayStatus::Ok,
    }
}

/// `model` with `status`: the tooltip says why the icon changed.
pub fn with_status(mut model: TrayModel, status: TrayStatus) -> TrayModel {
    model.status = status;
    match status {
        TrayStatus::Ok => {}
        TrayStatus::Offline => model.tooltip = format!("{} (offline, cached data)", model.tooltip),
        TrayStatus::Error => model.tooltip = "Octoloco: gh is not signed in".into(),
    }
    model
}

/// The status the stored gh check implies: not installed or not signed in is
/// an error; a network failure is offline; none stored yet is fine.
pub fn status_from_db(db: &Db) -> TrayStatus {
    match get_gh_status_with(db) {
        Ok(Some(s)) => match s.error {
            Some(super::gh_status::StoredGhError::Code(
                super::gh_status::CheckGhError::Network,
            )) => TrayStatus::Offline,
            _ if !s.installed || !s.authenticated => TrayStatus::Error,
            _ => TrayStatus::Ok,
        },
        _ => TrayStatus::Ok,
    }
}

/// The tray model from SQLite; idle when the inbox cannot be read yet
/// (e.g. no viewer stored before the first sync).
pub fn model_from_db(db: &Db) -> TrayModel {
    match (
        inbox_counts_with(db),
        inbox_list_with(db, Bucket::NeedsMe, None),
    ) {
        (Ok(c), Ok(rows)) => with_status(tray_model(&c, &rows), status_from_db(db)),
        _ => idle_model(),
    }
}

/// The platform tray, as the model needs it.
pub trait TrayPort: Send + Sync {
    /// Shows `model`: icon, tooltip and menu entries.
    fn show(&self, model: &TrayModel);
    /// A sync run started (`true`) or ended (`false`): the icon loops its
    /// sync frames meanwhile. Ports without an animation ignore it.
    fn set_syncing(&self, _on: bool) {}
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
        if E::NAME == SyncProgress::NAME {
            self.tray.set_syncing(true);
        }
        if E::NAME == SyncDone::NAME {
            self.tray.set_syncing(false);
            refresh_tray(&self.db, self.tray.as_ref());
        }
    }
}

/// The OS panel the tray sits on, from the main window's theme (dark by default).
fn current_panel(app: &tauri::AppHandle) -> Panel {
    match app.get_webview_window("main").and_then(|w| w.theme().ok()) {
        Some(tauri::Theme::Light) => Panel::Light,
        _ => Panel::Dark,
    }
}

/// Sets the tray icon for `model` (at sync `frame` while a run is going).
fn apply_icon(
    tray: &tauri::tray::TrayIcon,
    app: &tauri::AppHandle,
    model: &TrayModel,
    frame: Option<u8>,
) -> tauri::Result<()> {
    let asset = tray_asset(
        Platform::current(),
        current_panel(app),
        model.status,
        model.count,
        frame,
    );
    tray.set_icon(Some(tauri::image::Image::from_bytes(asset.png)?))?;
    // Setting an icon resets the template flag, so it is set after.
    tray.set_icon_as_template(asset.template)?;
    Ok(())
}

/// Milliseconds between sync frames (`DESIGN.md` 3b: about 90 ms).
const SYNC_FRAME_MS: u64 = 90;

/// The app's tray: a Tauri tray icon with a native menu.
pub struct TauriTray {
    app: tauri::AppHandle,
    tray: tauri::tray::TrayIcon,
    /// The model last shown; the sync loop draws over it and restores it.
    last: Arc<std::sync::Mutex<TrayModel>>,
    syncing: Arc<std::sync::atomic::AtomicBool>,
    looping: Arc<std::sync::atomic::AtomicBool>,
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
        if let Ok(mut last) = self.last.lock() {
            *last = model.clone();
        }
        apply_icon(&self.tray, &self.app, model, None)?;
        self.tray.set_tooltip(Some(&model.tooltip))?;
        self.tray.set_menu(Some(self.menu(model)?))?;
        // macOS shows the count as text next to the icon (a template cannot carry a badge).
        self.tray
            .set_title(tray_title(Platform::current(), model.status, model.count))?;
        self.window_badges(model);
        Ok(())
    }

    /// The Windows taskbar overlay and the macOS dock badge, on the main window.
    #[allow(unused_variables)]
    fn window_badges(&self, model: &TrayModel) {
        let Some(w) = self.app.get_webview_window("main") else {
            return;
        };
        #[cfg(target_os = "windows")]
        {
            let icon = super::tray_icons::overlay_png(model.status, model.count)
                .and_then(|b| tauri::image::Image::from_bytes(b).ok());
            let _ = w.set_overlay_icon(icon);
        }
        #[cfg(target_os = "macos")]
        {
            let _ = w.set_badge_label(super::tray_icons::dock_label(model.status, model.count));
        }
    }
}

impl TrayPort for TauriTray {
    fn show(&self, model: &TrayModel) {
        // A tray failure must never fail startup or a sync.
        let _ = self.try_show(model);
    }

    fn set_syncing(&self, on: bool) {
        use std::sync::atomic::Ordering::SeqCst;
        self.syncing.store(on, SeqCst);
        if !on || self.looping.swap(true, SeqCst) {
            return;
        }
        let (tray, app, last) = (self.tray.clone(), self.app.clone(), Arc::clone(&self.last));
        let (syncing, looping) = (Arc::clone(&self.syncing), Arc::clone(&self.looping));
        std::thread::spawn(move || {
            let model = |l: &Arc<std::sync::Mutex<TrayModel>>| {
                l.lock().map(|m| m.clone()).unwrap_or_else(|_| idle_model())
            };
            let mut frame = 0u8;
            loop {
                let _ = apply_icon(&tray, &app, &model(&last), Some(frame));
                frame = (frame + 1) % SYNC_FRAMES;
                std::thread::sleep(std::time::Duration::from_millis(SYNC_FRAME_MS));
                // Stop at a loop boundary, so a short sync plays at most one loop.
                if !syncing.load(SeqCst) && frame == 0 {
                    break;
                }
            }
            looping.store(false, SeqCst);
            let _ = apply_icon(&tray, &app, &model(&last), None);
        });
    }
}

/// The tray and the database, kept as app state so a theme change can redraw it.
pub struct TrayHandle {
    pub tray: Arc<dyn TrayPort>,
    pub db: Arc<Db>,
}

/// Redraws the tray when the OS theme changes (the glyph colour follows it).
pub fn on_theme_changed(app: &tauri::AppHandle) {
    if let Some(h) = app.try_state::<TrayHandle>() {
        refresh_tray(&h.db, h.tray.as_ref());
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
        last: Arc::new(std::sync::Mutex::new(idle_model())),
        syncing: Arc::default(),
        looping: Arc::default(),
    });
    Ok(init_tray(db, port))
}

#[cfg(test)]
#[path = "tray_tests.rs"]
mod tray_tests;
