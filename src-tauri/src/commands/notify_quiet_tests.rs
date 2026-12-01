//! N14: quiet hours suppress notifications; a reason filter drops unmatched
//! items.

use super::notify_quiet::{NotifyPolicy, NotifyPolicyError, QuietHours, validate_policy};

fn hm(h: u16, m: u16) -> u16 {
    h * 60 + m
}

fn quiet(start: u16, end: u16) -> NotifyPolicy {
    NotifyPolicy {
        quiet_hours: Some(QuietHours {
            start_min: start,
            end_min: end,
        }),
        reasons: Vec::new(),
    }
}

#[test]
fn quiet_hours_suppress_notifications_inside_the_window() {
    let policy = quiet(hm(12, 0), hm(13, 0));
    assert!(!policy.should_notify("REVIEW_REQUESTED", hm(12, 0)));
    assert!(!policy.should_notify("REVIEW_REQUESTED", hm(12, 59)));
    assert!(policy.should_notify("REVIEW_REQUESTED", hm(13, 0)));
    assert!(policy.should_notify("REVIEW_REQUESTED", hm(11, 59)));
}

#[test]
fn quiet_hours_wrap_past_midnight() {
    let policy = quiet(hm(22, 0), hm(7, 0));
    for minute in [hm(22, 0), hm(23, 59), hm(0, 0), hm(3, 30), hm(6, 59)] {
        assert!(
            !policy.should_notify("CI_FAILING", minute),
            "minute {minute}"
        );
    }
    for minute in [hm(7, 0), hm(12, 0), hm(21, 59)] {
        assert!(
            policy.should_notify("CI_FAILING", minute),
            "minute {minute}"
        );
    }
}

#[test]
fn quiet_hours_suppress_every_item_in_a_batch() {
    let policy = quiet(hm(22, 0), hm(7, 0));
    let items = vec!["REVIEW_REQUESTED", "CI_FAILING", "MERGE_CONFLICT"];
    assert!(policy.filter(items.clone(), hm(23, 0), |r| r).is_empty());
    assert_eq!(policy.filter(items.clone(), hm(9, 0), |r| r), items);
}

#[test]
fn no_or_empty_quiet_window_never_suppresses() {
    let none = NotifyPolicy::default();
    let empty = quiet(hm(8, 0), hm(8, 0));
    for minute in [0, hm(8, 0), hm(23, 59)] {
        assert!(none.should_notify("READY_TO_MERGE", minute));
        assert!(empty.should_notify("READY_TO_MERGE", minute));
    }
}

#[test]
fn reason_filter_drops_unmatched_items() {
    let policy = NotifyPolicy {
        quiet_hours: None,
        reasons: vec!["REVIEW_REQUESTED".into(), "CI_FAILING".into()],
    };
    let items = vec![
        ("a", "REVIEW_REQUESTED"),
        ("b", "MERGE_CONFLICT"),
        ("c", "CI_FAILING"),
        ("d", "READY_TO_MERGE"),
    ];
    let kept: Vec<&str> = policy
        .filter(items, hm(10, 0), |(_, r)| r)
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(kept, vec!["a", "c"]);
    assert!(!policy.should_notify("MERGE_CONFLICT", hm(10, 0)));
}

#[test]
fn empty_reason_filter_keeps_every_reason() {
    let policy = NotifyPolicy::default();
    let items = vec!["REVIEW_REQUESTED", "MERGE_CONFLICT"];
    assert_eq!(policy.filter(items.clone(), hm(10, 0), |r| r), items);
}

#[test]
fn quiet_hours_and_reason_filter_combine() {
    let mut policy = quiet(hm(22, 0), hm(7, 0));
    policy.reasons = vec!["CI_FAILING".into()];
    assert!(policy.should_notify("CI_FAILING", hm(10, 0)));
    assert!(!policy.should_notify("REVIEW_REQUESTED", hm(10, 0)));
    assert!(!policy.should_notify("CI_FAILING", hm(23, 0)));
}

#[test]
fn validate_rejects_bad_bounds_and_unknown_reasons() {
    assert_eq!(validate_policy(&quiet(hm(22, 0), hm(7, 0))), Ok(()));
    assert_eq!(
        validate_policy(&quiet(24 * 60, 0)),
        Err(NotifyPolicyError::BadQuietHours)
    );
    let unknown = NotifyPolicy {
        quiet_hours: None,
        reasons: vec!["NOT_A_REASON".into()],
    };
    assert_eq!(
        validate_policy(&unknown),
        Err(NotifyPolicyError::UnknownReason)
    );
}
