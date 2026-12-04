//! N9 (#225): the tray popover. A left click on the tray icon opens a small
//! window loading the tray view, which reads [`tray_popover_view`]: the
//! Needs-me count and the top five Needs-me rows (same order as the tray menu).
//!
//! [`PopoverPort`] is the seam to the platform window; the app's is
//! [`TauriPopover`], tests use a mock.

use std::sync::Arc;

use serde::Serialize;
use specta::Type;
use tauri::State;

use super::inbox::{Bucket, InboxError, InboxRow, inbox_counts_with, inbox_list_with};
use super::tray::{MAX_ENTRIES, top_needs_me};
use crate::db::Db;

/// Label of the popover window.
pub const POPOVER_LABEL: &str = "tray";
/// What the popover window loads: the web app in its tray view.
pub const POPOVER_URL: &str = "index.html?view=tray";

/// What the tray view shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct TrayPopoverView {
    pub needs_me: u32,
    pub rows: Vec<InboxRow>,
}

pub fn tray_popover_view_with(db: &Db) -> Result<TrayPopoverView, InboxError> {
    let counts = inbox_counts_with(db)?;
    let rows = inbox_list_with(db, Bucket::NeedsMe, None)?;
    Ok(TrayPopoverView {
        needs_me: counts.needs_me,
        rows: top_needs_me(&rows)
            .into_iter()
            .take(MAX_ENTRIES)
            .cloned()
            .collect(),
    })
}

#[tauri::command]
#[specta::specta]
pub fn tray_popover_view(db: State<'_, Arc<Db>>) -> Result<TrayPopoverView, InboxError> {
    tray_popover_view_with(&db)
}

/// The platform window, as a tray click needs it.
pub trait PopoverPort {
    /// Opens (or shows and focuses, if already open) the window `label` on `url`.
    fn open(&self, label: &str, url: &str);
}

/// What a left tray click does: open the popover window on the tray view.
pub fn on_tray_click(port: &dyn PopoverPort) {
    port.open(POPOVER_LABEL, POPOVER_URL);
}

/// The app's popover: a small undecorated Tauri webview window.
pub struct TauriPopover {
    pub app: tauri::AppHandle,
}

impl PopoverPort for TauriPopover {
    fn open(&self, label: &str, url: &str) {
        use tauri::Manager;
        // A window failure must never take the app down.
        if let Some(w) = self.app.get_webview_window(label) {
            let _ = w.show();
            let _ = w.set_focus();
            return;
        }
        let _ =
            tauri::WebviewWindowBuilder::new(&self.app, label, tauri::WebviewUrl::App(url.into()))
                .title("Octoloco")
                .inner_size(360.0, 420.0)
                .resizable(false)
                .decorations(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .build();
    }
}

#[cfg(test)]
#[path = "tray_popover_tests.rs"]
mod tray_popover_tests;
