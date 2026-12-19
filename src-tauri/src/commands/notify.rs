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
use super::notify_digest::{DigestSetting, digest_setting, summary};
use super::notify_quiet::{NotifyPolicy, load_policy};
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
    /// Node ids waiting for the next digest, in arrival order.
    pending: Vec<String>,
    /// The local day (see [`local_day`]) the last digest was due on.
    digest_day: Option<i64>,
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

    /// Handles the Needs-me `rows` after a sync at `now`, with no quiet
    /// hours and no reason filter. See [`Notifier::observe_with_policy`].
    pub fn observe(&self, rows: &[InboxRow], enabled: bool, now: Duration) {
        self.observe_with_policy(rows, enabled, now, &NotifyPolicy::default(), 0);
    }

    /// Handles the Needs-me `rows` after a sync at `now` (N20). Each row
    /// not yet seen is recorded; when `enabled` is on, the new rows that
    /// `policy` lets through at the local `minute` of the day (its quiet
    /// hours and reason filter, by each row's reason code) are passed to
    /// [`Notifier::notify`] once. The policy only suppresses: dedup and the
    /// rate limit still apply, and a row it drops is not shown later.
    pub fn observe_with_policy(
        &self,
        rows: &[InboxRow],
        enabled: bool,
        now: Duration,
        policy: &NotifyPolicy,
        minute: u16,
    ) {
        // Not collecting for a digest: anything waiting for one is dropped.
        self.lock().pending.clear();
        let fresh: Vec<&InboxRow> = rows
            .iter()
            .filter(|row| self.lock().seen.insert(row.node_id.clone()))
            .collect();
        if !enabled {
            return;
        }
        for row in policy.filter(fresh, minute, |r| r.reason.as_str()) {
            self.notify(row, now);
        }
    }

    /// The digest counterpart of [`Notifier::observe_with_policy`]. New rows
    /// that the reason filter allows wait; quiet hours do not apply, as the
    /// user chose the hour. On the first call at or after `digest.at_min`
    /// (local `minute`) on a day not yet served (`day`), one summary of the
    /// waiting rows that are still Needs-me in `rows` is shown, and the wait
    /// starts over. A day with nothing waiting still counts as served.
    pub fn observe_digest(
        &self,
        rows: &[InboxRow],
        digest: DigestSetting,
        policy: &NotifyPolicy,
        minute: u16,
        day: i64,
    ) {
        let message = {
            let mut l = self.lock();
            let fresh: Vec<&InboxRow> = rows
                .iter()
                .filter(|row| l.seen.insert(row.node_id.clone()))
                .collect();
            let allowed: Vec<String> = fresh
                .into_iter()
                .filter(|r| policy.allows_reason(&r.reason))
                .map(|r| r.node_id.clone())
                .collect();
            l.pending.extend(allowed);
            if minute < digest.at_min || l.digest_day == Some(day) {
                return;
            }
            l.digest_day = Some(day);
            let waiting = std::mem::take(&mut l.pending);
            let still: Vec<&InboxRow> = rows
                .iter()
                .filter(|r| waiting.contains(&r.node_id))
                .collect();
            (!still.is_empty()).then(|| summary(&still))
        };
        if let Some((title, body)) = message {
            self.port.show(&title, &body);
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

/// The local time of day in minutes since midnight (0..1440).
pub fn local_minute_of_day() -> u16 {
    use chrono::Timelike;
    let now = chrono::Local::now();
    (now.hour() * 60 + now.minute()) as u16
}

/// The local calendar day as a day number, for once-a-day decisions.
pub fn local_day() -> i64 {
    use chrono::Datelike;
    i64::from(chrono::Local::now().date_naive().num_days_from_ce())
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
            let policy = load_policy(&self.db);
            let digest = digest_setting(&self.db);
            if enabled && digest.enabled {
                self.notifier.observe_digest(
                    &needs_me_rows(&self.db),
                    digest,
                    &policy,
                    local_minute_of_day(),
                    local_day(),
                );
            } else {
                self.notifier.observe_with_policy(
                    &needs_me_rows(&self.db),
                    enabled,
                    self.notifier.elapsed(),
                    &policy,
                    local_minute_of_day(),
                );
            }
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
