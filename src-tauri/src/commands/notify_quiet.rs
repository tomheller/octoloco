//! Notification quiet hours and reason filters (N14). The policy is pure: the
//! caller supplies the local minute of day, so [`NotifyPolicy`] reads no clock
//! and can be applied to any candidate notification. The typed commands at the
//! bottom store the two halves of the policy in the settings table.

use std::sync::Arc;

use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::db::Db;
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
    Database,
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

// --- App wiring: the reason filter and the quiet window are stored under
// their own setting keys, so each set replaces only its own half. ---

/// Setting key for the reason filter (a JSON array of reason codes).
pub const REASONS_KEY: &str = "notify_reasons";
/// Setting key for the quiet window (JSON `QuietHours`, or `null` when unset).
pub const QUIET_KEY: &str = "notify_quiet_hours";

fn stored_json(db: &Db, key: &str) -> Option<String> {
    db.read(|c| {
        Ok(
            c.query_row("SELECT value FROM setting WHERE key = ?1", [key], |r| {
                r.get::<_, String>(0)
            })
            .optional()?,
        )
    })
    .ok()
    .flatten()
}

fn store_json(db: &Db, key: &str, json: String) -> Result<(), NotifyPolicyError> {
    db.write(|c| {
        c.execute(
            "INSERT INTO setting (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![key, json],
        )?;
        Ok(())
    })
    .map_err(|_| NotifyPolicyError::Database)
}

/// The stored reason filter. Empty when unset or unreadable (every reason
/// may notify).
pub fn notify_reasons(db: &Db) -> Vec<String> {
    stored_json(db, REASONS_KEY)
        .and_then(|json| serde_json::from_str::<Vec<String>>(&json).ok())
        .unwrap_or_default()
}

/// The stored quiet window. `None` when unset or unreadable.
pub fn quiet_hours(db: &Db) -> Option<QuietHours> {
    stored_json(db, QUIET_KEY)
        .and_then(|json| serde_json::from_str::<Option<QuietHours>>(&json).ok())
        .flatten()
}

/// The whole policy as the notifier applies it.
pub fn load_policy(db: &Db) -> NotifyPolicy {
    NotifyPolicy {
        quiet_hours: quiet_hours(db),
        reasons: notify_reasons(db),
    }
}

/// Stores the reason filter after checking every code is known.
pub fn set_notify_reasons_with(db: &Db, reasons: Vec<String>) -> Result<(), NotifyPolicyError> {
    validate_policy(&NotifyPolicy {
        quiet_hours: None,
        reasons: reasons.clone(),
    })?;
    let json = serde_json::to_string(&reasons).map_err(|_| NotifyPolicyError::Database)?;
    store_json(db, REASONS_KEY, json)
}

/// Stores the quiet window after checking its bounds; `None` clears it.
pub fn set_quiet_hours_with(db: &Db, quiet: Option<QuietHours>) -> Result<(), NotifyPolicyError> {
    validate_policy(&NotifyPolicy {
        quiet_hours: quiet,
        reasons: Vec::new(),
    })?;
    let json = serde_json::to_string(&quiet).map_err(|_| NotifyPolicyError::Database)?;
    store_json(db, QUIET_KEY, json)
}

/// Reads the reason filter. Empty means every reason may notify.
#[tauri::command]
#[specta::specta]
pub fn get_notify_reasons(db: tauri::State<'_, Arc<Db>>) -> Vec<String> {
    notify_reasons(&db)
}

/// Stores the reason filter; an empty list lets every reason notify.
#[tauri::command]
#[specta::specta]
pub fn set_notify_reasons(
    db: tauri::State<'_, Arc<Db>>,
    reasons: Vec<String>,
) -> Result<(), NotifyPolicyError> {
    set_notify_reasons_with(&db, reasons)
}

/// Reads the quiet window, or `null` when none is set.
#[tauri::command]
#[specta::specta]
pub fn get_quiet_hours(db: tauri::State<'_, Arc<Db>>) -> Option<QuietHours> {
    quiet_hours(&db)
}

/// Stores the quiet window; `null` clears it.
#[tauri::command]
#[specta::specta]
pub fn set_quiet_hours(
    db: tauri::State<'_, Arc<Db>>,
    quiet_hours: Option<QuietHours>,
) -> Result<(), NotifyPolicyError> {
    set_quiet_hours_with(&db, quiet_hours)
}

#[cfg(test)]
mod command_tests {
    use super::*;
    use std::{path::PathBuf, time::SystemTime};

    struct TempDb {
        db: Db,
        dir: PathBuf,
    }

    impl Drop for TempDb {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn temp_db(tag: &str) -> TempDb {
        let dir = std::env::temp_dir().join(format!(
            "octoloco-n14-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Db::open(&dir.join("t.db")).unwrap();
        TempDb { db, dir }
    }

    fn window(start_min: u16, end_min: u16) -> Option<QuietHours> {
        Some(QuietHours { start_min, end_min })
    }

    #[test]
    fn n14_reason_filter_command_sets_and_reads_back() {
        let t = temp_db("reasons");
        assert!(notify_reasons(&t.db).is_empty());
        let filter = vec!["CI_FAILING".to_string(), "REVIEW_REQUESTED".to_string()];
        set_notify_reasons_with(&t.db, filter.clone()).unwrap();
        assert_eq!(notify_reasons(&t.db), filter);
        set_notify_reasons_with(&t.db, Vec::new()).unwrap();
        assert!(notify_reasons(&t.db).is_empty());
    }

    #[test]
    fn n14_quiet_hours_command_sets_and_reads_back() {
        let t = temp_db("quiet");
        assert_eq!(quiet_hours(&t.db), None);
        set_quiet_hours_with(&t.db, window(22 * 60, 7 * 60)).unwrap();
        assert_eq!(quiet_hours(&t.db), window(22 * 60, 7 * 60));
        set_quiet_hours_with(&t.db, None).unwrap();
        assert_eq!(quiet_hours(&t.db), None);
    }

    #[test]
    fn n14_each_set_keeps_the_other_half_of_the_policy() {
        let t = temp_db("halves");
        set_notify_reasons_with(&t.db, vec!["CI_FAILING".into()]).unwrap();
        set_quiet_hours_with(&t.db, window(9 * 60, 10 * 60)).unwrap();
        assert_eq!(
            load_policy(&t.db),
            NotifyPolicy {
                quiet_hours: window(9 * 60, 10 * 60),
                reasons: vec!["CI_FAILING".into()],
            }
        );
    }

    #[test]
    fn n14_rejected_values_are_not_stored() {
        let t = temp_db("reject");
        set_quiet_hours_with(&t.db, window(1, 2)).unwrap();
        assert_eq!(
            set_quiet_hours_with(&t.db, window(24 * 60, 0)),
            Err(NotifyPolicyError::BadQuietHours)
        );
        assert_eq!(quiet_hours(&t.db), window(1, 2));
        assert_eq!(
            set_notify_reasons_with(&t.db, vec!["NOT_A_REASON".into()]),
            Err(NotifyPolicyError::UnknownReason)
        );
        assert!(notify_reasons(&t.db).is_empty());
    }
}
