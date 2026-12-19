//! The digest: one summary a day at the chosen time instead of one
//! notification per PR.

use super::super::notify::{Notifier, NotifyPort};
use super::super::notify_quiet::NotifyPolicy;
use super::*;
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Default)]
struct MockPort(Mutex<Vec<(String, String)>>);

impl MockPort {
    fn shown(&self) -> Vec<(String, String)> {
        self.0.lock().unwrap().clone()
    }
}

impl NotifyPort for MockPort {
    fn show(&self, title: &str, body: &str) {
        self.0
            .lock()
            .unwrap()
            .push((title.to_string(), body.to_string()));
    }
}

fn row(n: u32, reason: &str) -> InboxRow {
    InboxRow {
        node_id: format!("PR_digest{n:04}"),
        repo_id: 1,
        number: n,
        title: format!("Row {n}"),
        url: format!("https://github.com/acme/widgets/pull/{n}"),
        author_login: Some("alice".into()),
        is_draft: false,
        my_role: "REVIEWER".into(),
        bucket: "NEEDS_ME".into(),
        reason: reason.into(),
        urgency: 10,
        is_stale: false,
        pinned: false,
        disposition: "INBOX".into(),
        remote_updated_at: "2026-11-05T10:00:00Z".into(),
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

fn setup() -> (Arc<MockPort>, Notifier) {
    let port = Arc::new(MockPort::default());
    (Arc::clone(&port), Notifier::new(port))
}

const NINE: DigestSetting = DigestSetting {
    enabled: true,
    at_min: 9 * 60,
};

#[test]
fn nothing_is_shown_before_the_digest_time() {
    let (port, n) = setup();
    let rows = [row(1, "REVIEW_REQUESTED")];
    n.observe_digest(&rows, NINE, &NotifyPolicy::default(), 8 * 60 + 59, 100);
    assert!(port.shown().is_empty());
}

#[test]
fn one_summary_lists_what_arrived_and_counts_the_rest() {
    let (port, n) = setup();
    let early: Vec<InboxRow> = (1..=2).map(|i| row(i, "REVIEW_REQUESTED")).collect();
    n.observe_digest(&early, NINE, &NotifyPolicy::default(), 7 * 60, 100);
    let all: Vec<InboxRow> = (1..=5).map(|i| row(i, "REVIEW_REQUESTED")).collect();
    n.observe_digest(&all, NINE, &NotifyPolicy::default(), 9 * 60, 100);
    let shown = port.shown();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].0, "Octoloco: 5 PRs need you");
    assert_eq!(
        shown[0].1,
        "acme/widgets#1 Row 1\nacme/widgets#2 Row 2\nacme/widgets#3 Row 3\nand 2 more"
    );
}

#[test]
fn only_one_digest_a_day_and_the_next_day_starts_over() {
    let (port, n) = setup();
    let p = NotifyPolicy::default();
    n.observe_digest(&[row(1, "REVIEW_REQUESTED")], NINE, &p, 9 * 60, 100);
    n.observe_digest(
        &[row(1, "REVIEW_REQUESTED"), row(2, "REVIEW_REQUESTED")],
        NINE,
        &p,
        10 * 60,
        100,
    );
    assert_eq!(
        port.shown().len(),
        1,
        "the second sync that day adds nothing"
    );
    n.observe_digest(
        &[row(1, "REVIEW_REQUESTED"), row(2, "REVIEW_REQUESTED")],
        NINE,
        &p,
        9 * 60,
        101,
    );
    let shown = port.shown();
    assert_eq!(shown.len(), 2);
    assert_eq!(shown[1].0, "Octoloco: 1 PR needs you");
    assert_eq!(shown[1].1, "acme/widgets#2 Row 2");
}

#[test]
fn a_pr_no_longer_needs_me_by_digest_time_is_left_out() {
    let (port, n) = setup();
    let p = NotifyPolicy::default();
    n.observe_digest(
        &[row(1, "REVIEW_REQUESTED"), row(2, "REVIEW_REQUESTED")],
        NINE,
        &p,
        7 * 60,
        100,
    );
    n.observe_digest(&[row(2, "REVIEW_REQUESTED")], NINE, &p, 9 * 60, 100);
    assert_eq!(port.shown()[0].1, "acme/widgets#2 Row 2");
}

#[test]
fn the_reason_filter_applies_but_quiet_hours_do_not() {
    let (port, n) = setup();
    let p = NotifyPolicy {
        quiet_hours: Some(super::super::notify_quiet::QuietHours {
            start_min: 8 * 60,
            end_min: 12 * 60,
        }),
        reasons: vec!["CI_FAILING".into()],
    };
    let rows = [row(1, "REVIEW_REQUESTED"), row(2, "CI_FAILING")];
    n.observe_digest(&rows, NINE, &p, 9 * 60, 100);
    let shown = port.shown();
    assert_eq!(
        shown.len(),
        1,
        "sent inside quiet hours: the user chose the hour"
    );
    assert_eq!(shown[0].1, "acme/widgets#2 Row 2");
}

#[test]
fn an_empty_day_shows_nothing_and_counts_as_served() {
    let (port, n) = setup();
    let p = NotifyPolicy::default();
    n.observe_digest(&[], NINE, &p, 9 * 60, 100);
    n.observe_digest(&[row(1, "REVIEW_REQUESTED")], NINE, &p, 11 * 60, 100);
    assert!(port.shown().is_empty());
}

struct TempDb {
    db: Db,
    dir: PathBuf,
}
impl Drop for TempDb {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn the_setting_defaults_off_round_trips_and_refuses_a_bad_time() {
    let dir = std::env::temp_dir().join(format!("octoloco-digest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let t = TempDb {
        db: Db::open(&dir.join("t.db")).unwrap(),
        dir,
    };
    assert_eq!(digest_setting(&t.db), DigestSetting::default());
    assert!(!digest_setting(&t.db).enabled);
    let s = DigestSetting {
        enabled: true,
        at_min: 17 * 60 + 30,
    };
    set_digest_with(&t.db, s).unwrap();
    assert_eq!(digest_setting(&t.db), s);
    assert_eq!(
        set_digest_with(
            &t.db,
            DigestSetting {
                enabled: true,
                at_min: 24 * 60
            }
        ),
        Err(DigestError::BadTime)
    );
    assert_eq!(digest_setting(&t.db), s);
}
