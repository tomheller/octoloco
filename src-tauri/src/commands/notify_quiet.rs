//! Notification quiet hours and reason filters (N14). Pure policy: the caller
//! supplies the local minute of day, so this module reads no clock, database
//! or settings store and can be applied to any candidate notification.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::inbox::Reason;

/// Minutes in a day; quiet-hour bounds are `0..MINUTES_PER_DAY`.
pub const MINUTES_PER_DAY: u16 = 24 * 60;

/// A daily quiet window in local minutes since midnight. `start == end` is an
/// empty window; `start > end` wraps past midnight (e.g. 22:00 to 07:00).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct QuietHours {
    pub start_min: u16,
    pub end_min: u16,
}

impl QuietHours {
    /// Whether `minute` (local minutes since midnight) falls inside the
    /// window. The start is inclusive, the end exclusive.
    pub fn contains(self, minute: u16) -> bool {
        let minute = minute % MINUTES_PER_DAY;
        let (start, end) = (self.start_min, self.end_min);
        if start == end {
            false
        } else if start < end {
            start <= minute && minute < end
        } else {
            minute >= start || minute < end
        }
    }

    /// Whether both bounds are valid minutes of the day.
    pub fn is_valid(self) -> bool {
        self.start_min < MINUTES_PER_DAY && self.end_min < MINUTES_PER_DAY
    }
}

/// How notifications are gated: an optional quiet window and the reason
/// codes allowed to notify (empty means every reason may notify).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct NotifyPolicy {
    pub quiet_hours: Option<QuietHours>,
    pub reasons: Vec<String>,
}

impl NotifyPolicy {
    /// Whether the policy is in its quiet window at `minute`.
    pub fn is_quiet(&self, minute: u16) -> bool {
        self.quiet_hours.is_some_and(|q| q.contains(minute))
    }

    /// Whether the reason filter lets `reason` through.
    pub fn allows_reason(&self, reason: &str) -> bool {
        self.reasons.is_empty() || self.reasons.iter().any(|r| r == reason)
    }

    /// Whether a notification for `reason` may fire at local `minute`.
    pub fn should_notify(&self, reason: &str, minute: u16) -> bool {
        !self.is_quiet(minute) && self.allows_reason(reason)
    }

    /// Keep only the candidates that may notify at `minute`; during quiet
    /// hours nothing is kept.
    pub fn filter<T, F>(&self, items: Vec<T>, minute: u16, reason_of: F) -> Vec<T>
    where
        F: Fn(&T) -> &str,
    {
        if self.is_quiet(minute) {
            return Vec::new();
        }
        items
            .into_iter()
            .filter(|item| self.allows_reason(reason_of(item)))
            .collect()
    }
}

/// Why a policy is rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum NotifyPolicyError {
    BadQuietHours,
    UnknownReason,
}

/// Validate a policy from Settings: quiet-hour bounds within the day and
/// every reason a known [`Reason`] code.
pub fn validate_policy(policy: &NotifyPolicy) -> Result<(), NotifyPolicyError> {
    if policy.quiet_hours.is_some_and(|q| !q.is_valid()) {
        return Err(NotifyPolicyError::BadQuietHours);
    }
    let known = |code: &String| Reason::ALL.iter().any(|r| r.as_str() == code);
    if !policy.reasons.iter().all(known) {
        return Err(NotifyPolicyError::UnknownReason);
    }
    Ok(())
}
