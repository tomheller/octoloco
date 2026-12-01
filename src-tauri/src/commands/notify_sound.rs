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
