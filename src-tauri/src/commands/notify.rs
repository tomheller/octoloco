//! Native notifications for new Needs-me PRs (N10).
//!
//! * [`Notifier`] is the one place that decides whether a row is shown: it
//!   is opt-in (off unless the stored setting is on), deduplicates by PR
//!   node id, and rate-limits to [`RATE_MAX`] shown notifications per
//!   [`RATE_WINDOW`]. Rows that are not shown are still remembered, so a
//!   burst never fires late.
//! * [`NotifyPort`] is the seam to the platform; the app's is
//!   [`PluginNotify`], which uses the registered notification plugin, and
//!   tests use a mock.
//! * [`NotifySink`] wraps the sync runner's event sink: on `sync://done` it
//!   reads the Needs-me rows from SQLite and calls the notifier once for
//!   each row. It is seeded at startup so PRs that were already Needs-me
//!   before the app opened do not notify.

use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rusqlite::OptionalExtension;
use serde::Serialize;
use tauri_specta::Event;

use super::inbox::{Bucket, InboxRow, inbox_list_with};
use crate::db::Db;
use crate::events::{EventSink, SyncDone};

/// Setting key for the opt-in (stored as a JSON boolean).
pub const NOTIFY_KEY: &str = "notify_needs_me";
/// Most notifications shown in one [`RATE_WINDOW`].
pub const RATE_MAX: usize = 3;
/// Length of the rate-limit window.
pub const RATE_WINDOW: Duration = Duration::from_secs(60);

/// The platform notification, as the notifier needs it.
pub trait NotifyPort: Send + Sync {
    /// Shows one native notification.
    fn show(&self, title: &str, body: &str);
}

/// The app's notifications: the registered notification plugin.
pub struct PluginNotify(pub tauri::AppHandle);

impl NotifyPort for PluginNotify {
    fn show(&self, title: &str, body: &str) {
        use tauri_plugin_notification::NotificationExt;
        if let Err(e) = self
            .0
            .notification()
            .builder()
            .title(title)
            .body(body)
            .show()
        {
            tracing::warn!(error = %e, "native notification failed");
        }
    }
}

#[derive(Default)]
struct Ledger {
    /// Node ids already handled (shown, suppressed or skipped while off).
    seen: HashSet<String>,
    /// When each shown notification was sent, oldest first.
    sent: VecDeque<Duration>,
}

/// Decides which Needs-me rows become native notifications.
pub struct Notifier {
    port: Arc<dyn NotifyPort>,
    ledger: Mutex<Ledger>,
    started: Instant,
}

impl Notifier {
    pub fn new(port: Arc<dyn NotifyPort>) -> Self {
        Self {
            port,
            ledger: Mutex::new(Ledger::default()),
            started: Instant::now(),
        }
    }

    /// Time since the notifier was created; the clock for rate limiting.
    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// Marks `rows` as already seen without showing anything.
    pub fn seed(&self, rows: &[InboxRow]) {
        let mut l = self.lock();
        l.seen.extend(rows.iter().map(|r| r.node_id.clone()));
    }

    /// Handles the Needs-me `rows` after a sync at `now`. Each row not yet
    /// seen is passed to [`Notifier::notify`] once; when `enabled` is off
    /// they are only recorded as seen.
    pub fn observe(&self, rows: &[InboxRow], enabled: bool, now: Duration) {
        for row in rows {
            let fresh = self.lock().seen.insert(row.node_id.clone());
            if fresh && enabled {
                self.notify(row, now);
            }
        }
    }

    /// Shows the notification for one new row unless the rate limit is
    /// full; a suppressed row is dropped, not queued.
    pub fn notify(&self, row: &InboxRow, now: Duration) {
        let allowed = {
            let mut l = self.lock();
            while let Some(&t) = l.sent.front() {
                if now.saturating_sub(t) < RATE_WINDOW {
                    break;
                }
                l.sent.pop_front();
            }
            if l.sent.len() < RATE_MAX {
                l.sent.push_back(now);
                true
            } else {
                false
            }
        };
        if allowed {
            let body = format!("{}#{} {}", row.repo_full_name, row.number, row.title);
            self.port.show("Octoloco: a PR needs you", &body);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Ledger> {
        self.ledger.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Whether notifications are switched on. Off unless the stored value is
/// `true`; unreadable storage counts as off.
pub fn notify_enabled(db: &Db) -> bool {
    db.read(|c| {
        Ok(c.query_row(
            "SELECT value FROM setting WHERE key = ?1",
            [NOTIFY_KEY],
            |r| r.get::<_, String>(0),
        )
        .optional()?)
    })
    .ok()
    .flatten()
    .and_then(|json| serde_json::from_str::<bool>(&json).ok())
    .unwrap_or(false)
}

/// The Needs-me rows from SQLite; empty when the inbox cannot be read yet.
fn needs_me_rows(db: &Db) -> Vec<InboxRow> {
    inbox_list_with(db, Bucket::NeedsMe, None).unwrap_or_default()
}

/// The sync runner's event sink: forwards every event to `inner`, and on
/// `sync://done` notifies the new Needs-me rows.
pub struct NotifySink<S> {
    pub inner: S,
    pub db: Arc<Db>,
    pub notifier: Arc<Notifier>,
}

impl<S> NotifySink<S> {
    /// Builds the sink and seeds the notifier with the rows that are
    /// already Needs-me, so only later arrivals notify.
    pub fn new(inner: S, db: Arc<Db>, notifier: Arc<Notifier>) -> Self {
        notifier.seed(&needs_me_rows(&db));
        Self {
            inner,
            db,
            notifier,
        }
    }
}

impl<S: EventSink> EventSink for NotifySink<S> {
    fn emit<E: Event + Serialize + Clone>(&self, event: &E) {
        self.inner.emit(event);
        if E::NAME == SyncDone::NAME {
            let enabled = notify_enabled(&self.db);
            self.notifier
                .observe(&needs_me_rows(&self.db), enabled, self.notifier.elapsed());
        }
    }
}

/// Stores the opt-in flag.
pub fn set_notify_enabled(db: &Db, enabled: bool) -> Result<(), super::settings::SettingsError> {
    db.write(|c| {
        c.execute(
            "INSERT INTO setting (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![NOTIFY_KEY, serde_json::to_string(&enabled)?],
        )?;
        Ok(())
    })
    .map_err(|_| super::settings::SettingsError::Database)
}

/// Reads the native-notifications on/off setting (off by default), per N18.
#[tauri::command]
#[specta::specta]
pub fn get_notifications_enabled(db: tauri::State<'_, Arc<Db>>) -> bool {
    notify_enabled(&db)
}

/// Stores the native-notifications on/off setting, per N18.
#[tauri::command]
#[specta::specta]
pub fn set_notifications_enabled(
    db: tauri::State<'_, Arc<Db>>,
    enabled: bool,
) -> Result<(), super::settings::SettingsError> {
    set_notify_enabled(&db, enabled)
}

#[cfg(test)]
#[path = "notify_tests.rs"]
mod notify_tests;
