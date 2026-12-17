//! Notification sound alerts and quick actions (N14). Pure policy: the caller
//! supplies the ports that play a sound or act on a PR, so the sync runner
//! and the notification plugin can share it and tests can mock both.

use serde::{Deserialize, Serialize};
use specta::Type;

/// Plays the alert sound; the app implements it over the notification plugin.
pub trait SoundPort {
    fn play_alert(&self);
}

/// Play one alert for a batch of new NEEDS_ME items when sound alerts are
/// on. A batch with no new items, or alerts off, stays silent. Returns
/// whether a sound played.
pub fn alert_new_needs_me<T>(sound_on: bool, new_items: &[T], port: &dyn SoundPort) -> bool {
    if !sound_on || new_items.is_empty() {
        return false;
    }
    port.play_alert();
    true
}

/// The buttons a notification offers. Each id is the action id the
/// notification plugin reports back when the button is pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum QuickAction {
    Open,
    MarkDone,
    Pin,
}

impl QuickAction {
    pub const ALL: [QuickAction; 3] = [QuickAction::Open, QuickAction::MarkDone, QuickAction::Pin];

    pub fn id(self) -> &'static str {
        match self {
            QuickAction::Open => "open",
            QuickAction::MarkDone => "mark_done",
            QuickAction::Pin => "pin",
        }
    }

    pub fn from_id(id: &str) -> Option<QuickAction> {
        QuickAction::ALL.into_iter().find(|a| a.id() == id)
    }
}

/// Carries out a quick action on one PR; the app implements it over the
/// detail view and the disposition commands.
pub trait QuickActionPort {
    fn open(&self, pr_id: &str) -> Result<(), String>;
    fn mark_done(&self, pr_id: &str) -> Result<(), String>;
    fn pin(&self, pr_id: &str) -> Result<(), String>;
}

/// Why a quick action did not run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum QuickActionError {
    UnknownAction,
    Failed(String),
}

/// Run the quick action the plugin reported as `action_id` for `pr_id`.
pub fn run_quick_action(
    action_id: &str,
    pr_id: &str,
    port: &dyn QuickActionPort,
) -> Result<QuickAction, QuickActionError> {
    let action = QuickAction::from_id(action_id).ok_or(QuickActionError::UnknownAction)?;
    let result = match action {
        QuickAction::Open => port.open(pr_id),
        QuickAction::MarkDone => port.mark_done(pr_id),
        QuickAction::Pin => port.pin(pr_id),
    };
    result.map(|()| action).map_err(QuickActionError::Failed)
}

// --- App wiring: the sync path plays the alert, a notification action runs
// its quick action. ---

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use rusqlite::OptionalExtension;
use tauri_specta::Event;

use super::inbox::{Bucket, InboxRow, inbox_list_with};
use crate::db::Db;
use crate::events::{EventSink, SyncDone};

/// Setting key for sound alerts (stored as a JSON boolean, off by default).
pub const SOUND_KEY: &str = "notify_sound";
/// The notification action type that carries the quick-action buttons.
pub const ACTION_TYPE: &str = "needs_me";
/// The notification's `extra` key holding the PR node id.
pub const EXTRA_PR_ID: &str = "pr_id";
/// The action id the plugin reports for a click on the notification body.
pub const TAP: &str = "tap";

/// Whether sound alerts are on. Off unless the stored value is `true`;
/// unreadable storage counts as off.
pub fn sound_alerts_enabled(db: &Db) -> bool {
    db.read(|c| {
        Ok(c.query_row(
            "SELECT value FROM setting WHERE key = ?1",
            [SOUND_KEY],
            |r| r.get::<_, String>(0),
        )
        .optional()?)
    })
    .ok()
    .flatten()
    .and_then(|json| serde_json::from_str::<bool>(&json).ok())
    .unwrap_or(false)
}

/// Stores the sound-alert flag.
pub fn set_sound_alerts_with(db: &Db, enabled: bool) -> Result<(), String> {
    db.write(|c| {
        c.execute(
            "INSERT INTO setting (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![SOUND_KEY, serde_json::to_string(&enabled)?],
        )?;
        Ok(())
    })
    .map_err(|_| "database".to_string())
}

/// Reads the sound-alert flag.
#[tauri::command]
#[specta::specta]
pub fn get_sound_alerts(db: tauri::State<'_, Arc<Db>>) -> bool {
    sound_alerts_enabled(&db)
}

/// Stores the sound-alert flag.
#[tauri::command]
#[specta::specta]
pub fn set_sound_alerts(
    db: tauri::State<'_, Arc<Db>>,
    enabled: bool,
) -> Result<(), super::settings::SettingsError> {
    set_sound_alerts_with(&db, enabled).map_err(|_| super::settings::SettingsError::Database)
}

/// The platform alert: a native notification that plays the alert sound and
/// offers the quick actions for `pr_id`.
pub trait AlertNotifier: Send + Sync {
    fn show_alert(&self, title: &str, body: &str, pr_id: &str);
}

/// The [`SoundPort`] for one batch of new Needs-me rows: playing the alert
/// shows one sounding notification for the newest row.
pub struct BatchSound<'a> {
    pub notifier: &'a dyn AlertNotifier,
    pub rows: &'a [InboxRow],
}

impl SoundPort for BatchSound<'_> {
    fn play_alert(&self) {
        let Some(first) = self.rows.first() else {
            return;
        };
        let title = match self.rows.len() {
            1 => "Octoloco: a PR needs you".to_string(),
            n => format!("Octoloco: {n} PRs need you"),
        };
        let body = format!("{}#{} {}", first.repo_full_name, first.number, first.title);
        self.notifier.show_alert(&title, &body, &first.node_id);
    }
}

/// The app's alert: the notification plugin, with the platform's default
/// alert sound and the [`ACTION_TYPE`] buttons.
pub struct PluginAlert(pub tauri::AppHandle);

/// The sound name passed to the plugin (a freedesktop sound name on Linux).
pub const ALERT_SOUND: &str = if cfg!(target_os = "linux") {
    "message-new-instant"
} else {
    "default"
};

impl AlertNotifier for PluginAlert {
    fn show_alert(&self, title: &str, body: &str, pr_id: &str) {
        use tauri_plugin_notification::NotificationExt;
        if let Err(e) = self
            .0
            .notification()
            .builder()
            .title(title)
            .body(body)
            .sound(ALERT_SOUND)
            .action_type_id(ACTION_TYPE)
            .extra(EXTRA_PR_ID, pr_id)
            .show()
        {
            tracing::warn!(error = %e, "sound alert failed");
        }
    }
}

/// Why a test notification could not be shown. A code only, never raw text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum TestNotifyError {
    /// The system refused or could not show the notification.
    Failed,
}

/// The title and body of a test notification; the sound test says so.
pub fn test_message(with_sound: bool) -> (&'static str, &'static str) {
    if with_sound {
        (
            "Octoloco: test sound",
            "If you heard a sound, alerts will sound like this.",
        )
    } else {
        (
            "Octoloco: test notification",
            "If you can read this, notifications work.",
        )
    }
}

/// Shows one test notification, silent or with the alert sound. It ignores
/// the on/off switches and the rate limit, because the point is to try the
/// system's settings, and it carries no PR and no quick actions.
#[tauri::command]
#[specta::specta]
pub fn send_test_notification(
    app: tauri::AppHandle,
    with_sound: bool,
) -> Result<(), TestNotifyError> {
    use tauri_plugin_notification::NotificationExt;
    let (title, body) = test_message(with_sound);
    let mut n = app.notification().builder().title(title).body(body);
    if with_sound {
        n = n.sound(ALERT_SOUND);
    }
    n.show().map_err(|e| {
        tracing::warn!(error = %e, "test notification failed");
        TestNotifyError::Failed
    })
}

/// The sync runner's event sink: forwards every event to `inner` and, on
/// `sync://done`, calls [`alert_new_needs_me`] with the Needs-me rows not
/// seen before. Seeded at construction so rows that were already Needs-me
/// when the app opened stay silent.
pub struct SoundSink<S> {
    pub inner: S,
    pub db: Arc<Db>,
    pub notifier: Arc<dyn AlertNotifier>,
    seen: Mutex<HashSet<String>>,
}

impl<S> SoundSink<S> {
    pub fn new(inner: S, db: Arc<Db>, notifier: Arc<dyn AlertNotifier>) -> Self {
        let seen = needs_me_rows(&db).into_iter().map(|r| r.node_id).collect();
        Self {
            inner,
            db,
            notifier,
            seen: Mutex::new(seen),
        }
    }

    /// Takes the Needs-me rows from SQLite, keeps those not seen yet, and
    /// alerts once for them. Returns whether a sound played.
    pub fn on_sync_done(&self) -> bool {
        let fresh: Vec<InboxRow> = {
            let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
            needs_me_rows(&self.db)
                .into_iter()
                .filter(|r| seen.insert(r.node_id.clone()))
                .collect()
        };
        let port = BatchSound {
            notifier: self.notifier.as_ref(),
            rows: &fresh,
        };
        alert_new_needs_me(sound_alerts_enabled(&self.db), &fresh, &port)
    }
}

fn needs_me_rows(db: &Db) -> Vec<InboxRow> {
    inbox_list_with(db, Bucket::NeedsMe, None).unwrap_or_default()
}

impl<S: EventSink> EventSink for SoundSink<S> {
    fn emit<E: Event + Serialize + Clone>(&self, event: &E) {
        self.inner.emit(event);
        if E::NAME == SyncDone::NAME {
            self.on_sync_done();
        }
    }
}

/// Opens a URL in the browser.
pub trait UrlOpener: Send + Sync {
    fn open_url(&self, url: &str) -> Result<(), String>;
}

/// The app's opener: the registered opener plugin.
pub struct PluginOpener(pub tauri::AppHandle);

impl UrlOpener for PluginOpener {
    fn open_url(&self, url: &str) -> Result<(), String> {
        use tauri_plugin_opener::OpenerExt;
        self.0
            .opener()
            .open_url(url, None::<&str>)
            .map_err(|e| e.to_string())
    }
}

/// The live [`QuickActionPort`]: opens the PR's URL, or marks it done or
/// pinned through the disposition commands.
pub struct DbQuickActions<O> {
    pub db: Arc<Db>,
    pub opener: O,
}

impl<O: UrlOpener> QuickActionPort for DbQuickActions<O> {
    fn open(&self, pr_id: &str) -> Result<(), String> {
        let url = self
            .db
            .read(|c| {
                Ok(c.query_row(
                    "SELECT url FROM pull_request WHERE node_id = ?1",
                    [pr_id],
                    |r| r.get::<_, String>(0),
                )
                .optional()?)
            })
            .map_err(|_| "database".to_string())?
            .ok_or_else(|| "unknown PR".to_string())?;
        self.opener.open_url(&url)
    }

    fn mark_done(&self, pr_id: &str) -> Result<(), String> {
        super::disposition::mark_done_with(&self.db, pr_id)
            .map(|_| ())
            .map_err(|e| format!("{e:?}"))
    }

    fn pin(&self, pr_id: &str) -> Result<(), String> {
        super::disposition::pin_with(&self.db, pr_id)
            .map(|_| ())
            .map_err(|e| format!("{e:?}"))
    }
}

/// Handles one action the notification plugin reported: a click on the
/// body (`tap`) opens the PR, a button runs its [`QuickAction`]. `pr_id` is
/// the notification's [`EXTRA_PR_ID`]; without it nothing runs.
pub fn on_notification_action(
    action_id: &str,
    pr_id: Option<&str>,
    port: &dyn QuickActionPort,
) -> Option<Result<QuickAction, QuickActionError>> {
    let pr_id = pr_id?;
    let action_id = if action_id == TAP {
        QuickAction::Open.id()
    } else {
        action_id
    };
    Some(run_quick_action(action_id, pr_id, port))
}

/// The buttons a sound alert offers.
fn action_titles(action: QuickAction) -> &'static str {
    match action {
        QuickAction::Open => "Open",
        QuickAction::MarkDone => "Mark done",
        QuickAction::Pin => "Pin",
    }
}

/// Registers the [`ACTION_TYPE`] buttons and the handler that dispatches
/// each reported action to [`run_quick_action`] over [`DbQuickActions`].
pub fn register_quick_actions(app: &tauri::AppHandle, db: Arc<Db>) -> tauri::Result<()> {
    use tauri_plugin_notification::{Action, ActionType, NotificationExt};
    let notification = app.notification();
    let actions = QuickAction::ALL
        .into_iter()
        .map(|a| Action::builder(a.id(), action_titles(a)).build())
        .collect();
    let to_tauri = |e: tauri_plugin_notification::Error| tauri::Error::Anyhow(e.into());
    notification
        .register_action_types(vec![
            ActionType::builder(ACTION_TYPE).actions(actions).build(),
        ])
        .map_err(to_tauri)?;
    let port = DbQuickActions {
        db,
        opener: PluginOpener(app.clone()),
    };
    notification
        .on_action(move |performed| {
            let pr_id = performed
                .notification()
                .and_then(|n| n.extra().get(EXTRA_PR_ID))
                .and_then(|v| v.as_str());
            if let Some(Err(e)) = on_notification_action(performed.action_id(), pr_id, &port) {
                tracing::warn!(error = ?e, "notification quick action failed");
            }
        })
        .map_err(to_tauri)?;
    Ok(())
}

#[cfg(test)]
mod test_notification_tests {
    use super::*;

    #[test]
    fn the_two_tests_say_what_they_check() {
        assert!(test_message(true).0.contains("sound"));
        assert!(test_message(false).0.contains("notification"));
        assert_ne!(test_message(true), test_message(false));
    }
}
