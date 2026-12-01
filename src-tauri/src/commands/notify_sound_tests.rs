//! N14: a new NEEDS_ME item plays a sound when sound alerts are on; a quick
//! action on a notification runs its action.

use std::cell::RefCell;

use super::notify_sound::{
    QuickAction, QuickActionError, QuickActionPort, SoundPort, alert_new_needs_me, run_quick_action,
};

#[derive(Default)]
struct MockSound {
    plays: RefCell<u32>,
}

impl SoundPort for MockSound {
    fn play_alert(&self) {
        *self.plays.borrow_mut() += 1;
    }
}

#[derive(Default)]
struct MockActions {
    calls: RefCell<Vec<(String, String)>>,
    fail: bool,
}

impl MockActions {
    fn record(&self, action: &str, pr_id: &str) -> Result<(), String> {
        self.calls
            .borrow_mut()
            .push((action.to_string(), pr_id.to_string()));
        if self.fail {
            Err("db down".into())
        } else {
            Ok(())
        }
    }
}

impl QuickActionPort for MockActions {
    fn open(&self, pr_id: &str) -> Result<(), String> {
        self.record("open", pr_id)
    }
    fn mark_done(&self, pr_id: &str) -> Result<(), String> {
        self.record("mark_done", pr_id)
    }
    fn pin(&self, pr_id: &str) -> Result<(), String> {
        self.record("pin", pr_id)
    }
}

#[test]
fn clause_1_new_needs_me_item_plays_a_sound_when_sound_alerts_are_on() {
    let sound = MockSound::default();
    assert!(alert_new_needs_me(true, &["pr-1"], &sound));
    assert_eq!(*sound.plays.borrow(), 1);
}

#[test]
fn clause_1_one_sound_per_batch_and_none_when_off_or_empty() {
    let sound = MockSound::default();
    assert!(alert_new_needs_me(true, &["pr-1", "pr-2", "pr-3"], &sound));
    assert_eq!(*sound.plays.borrow(), 1);
    assert!(!alert_new_needs_me(false, &["pr-4"], &sound));
    assert!(!alert_new_needs_me::<&str>(true, &[], &sound));
    assert_eq!(*sound.plays.borrow(), 1);
}

#[test]
fn clause_2_quick_action_on_a_notification_runs_its_action() {
    for action in QuickAction::ALL {
        let port = MockActions::default();
        assert_eq!(run_quick_action(action.id(), "pr-9", &port), Ok(action));
        assert_eq!(
            *port.calls.borrow(),
            vec![(action.id().to_string(), "pr-9".to_string())]
        );
    }
}

#[test]
fn clause_2_unknown_or_failing_quick_action_reports_an_error() {
    let port = MockActions::default();
    assert_eq!(
        run_quick_action("delete", "pr-9", &port),
        Err(QuickActionError::UnknownAction)
    );
    assert!(port.calls.borrow().is_empty());
    let failing = MockActions {
        fail: true,
        ..Default::default()
    };
    assert_eq!(
        run_quick_action("mark_done", "pr-9", &failing),
        Err(QuickActionError::Failed("db down".into()))
    );
}
