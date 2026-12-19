//! The notification digest: one native notification a day, at a time the
//! user picks, listing the PRs that began to need them since the last one,
//! instead of one notification per PR.
//!
//! The digest is set in Settings and stored under [`DIGEST_KEY`]. While it is
//! on, [`super::notify::Notifier::observe_digest`] collects the new Needs-me
//! rows (the reason filter still applies; quiet hours do not, since the user
//! chose the hour) and, on the first sync at or after `at_min` each day,
//! shows one summary and starts over.

use std::sync::Arc;

use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use specta::Type;

use super::inbox::InboxRow;
use crate::db::Db;

/// Setting key for the digest (JSON [`DigestSetting`]).
pub const DIGEST_KEY: &str = "notify_digest";
/// Most PRs named in the body; the rest are counted.
pub const DIGEST_LISTED: usize = 3;
const MINUTES_PER_DAY: u16 = 24 * 60;

/// Whether the digest replaces per-PR notifications, and when it is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct DigestSetting {
    pub enabled: bool,
    /// Local minutes since midnight (0..1440) from which the day's digest may be sent.
    pub at_min: u16,
}

impl Default for DigestSetting {
    fn default() -> Self {
        Self {
            enabled: false,
            at_min: 9 * 60,
        }
    }
}

/// Why a digest setting is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum DigestError {
    BadTime,
    Database,
}

/// The stored setting; the default (off, 09:00) when unset or unreadable.
pub fn digest_setting(db: &Db) -> DigestSetting {
    db.read(|c| {
        Ok(c.query_row(
            "SELECT value FROM setting WHERE key = ?1",
            [DIGEST_KEY],
            |r| r.get::<_, String>(0),
        )
        .optional()?)
    })
    .ok()
    .flatten()
    .and_then(|json| serde_json::from_str::<DigestSetting>(&json).ok())
    .filter(|s| s.at_min < MINUTES_PER_DAY)
    .unwrap_or_default()
}

/// Stores the setting after checking the time lies within the day.
pub fn set_digest_with(db: &Db, setting: DigestSetting) -> Result<(), DigestError> {
    if setting.at_min >= MINUTES_PER_DAY {
        return Err(DigestError::BadTime);
    }
    let json = serde_json::to_string(&setting).map_err(|_| DigestError::Database)?;
    db.write(|c| {
        c.execute(
            "INSERT INTO setting (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![DIGEST_KEY, json],
        )?;
        Ok(())
    })
    .map_err(|_| DigestError::Database)
}

/// Title and body for a digest of `rows` (not empty): the count, the first
/// few PRs by name, then how many more.
pub fn summary(rows: &[&InboxRow]) -> (String, String) {
    let n = rows.len();
    let title = if n == 1 {
        "Octoloco: 1 PR needs you".to_string()
    } else {
        format!("Octoloco: {n} PRs need you")
    };
    let mut lines: Vec<String> = rows
        .iter()
        .take(DIGEST_LISTED)
        .map(|r| format!("{}#{} {}", r.repo_full_name, r.number, r.title))
        .collect();
    if n > DIGEST_LISTED {
        lines.push(format!("and {} more", n - DIGEST_LISTED));
    }
    (title, lines.join("\n"))
}

/// Reads the digest setting (off by default).
#[tauri::command]
#[specta::specta]
pub fn get_notify_digest(db: tauri::State<'_, Arc<Db>>) -> DigestSetting {
    digest_setting(&db)
}

/// Stores the digest setting.
#[tauri::command]
#[specta::specta]
pub fn set_notify_digest(
    db: tauri::State<'_, Arc<Db>>,
    setting: DigestSetting,
) -> Result<(), DigestError> {
    set_digest_with(&db, setting)
}

#[cfg(test)]
#[path = "notify_digest_tests.rs"]
mod notify_digest_tests;
