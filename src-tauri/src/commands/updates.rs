//! In-app updates. The updater plugin reads `latest.json` from the project's
//! GitHub releases (see `plugins.updater` in tauri.conf.json), verifies the
//! signature of the bundle against the public key in that file, and replaces
//! the app. Nothing downloads until the user asks: `check_for_update` only
//! looks, `install_update` downloads and installs, `restart_app` relaunches.

use std::sync::{Arc, Mutex};

use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::db::Db;

const KEY: &str = "update_checks";

/// What the UI shows about an available version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct UpdateInfo {
    pub version: String,
    pub current: String,
    /// Release notes from the changelog, when the release carries them.
    pub notes: Option<String>,
}

/// Why a check or install did not complete. Codes only, never raw text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum UpdateError {
    /// The release feed could not be reached or does not exist yet.
    Unavailable,
    /// The download's signature did not verify; nothing was installed.
    BadSignature,
    /// Download or install failed (for example a package-managed Linux install).
    Install,
    /// `install_update` ran with nothing found by a check first.
    NothingPending,
    Database,
}

/// The update found by the last check, kept so Install does not re-check.
#[derive(Default)]
pub struct PendingUpdate(Mutex<Option<Update>>);

pub fn info_of(version: &str, current: &str, body: Option<&str>) -> UpdateInfo {
    let notes = body
        .map(str::trim)
        .filter(|b| !b.is_empty())
        .map(str::to_owned);
    UpdateInfo {
        version: version.to_owned(),
        current: current.to_owned(),
        notes,
    }
}

pub fn classify(e: &tauri_plugin_updater::Error) -> UpdateError {
    use tauri_plugin_updater::Error as E;
    match e {
        E::Minisign(_) | E::Base64(_) | E::SignatureUtf8(_) => UpdateError::BadSignature,
        E::ReleaseNotFound | E::Reqwest(_) | E::Network(_) | E::EmptyEndpoints => {
            UpdateError::Unavailable
        }
        _ => UpdateError::Install,
    }
}

/// Looks for a newer published release. `None` means up to date.
#[tauri::command]
#[specta::specta]
pub async fn check_for_update(
    app: tauri::AppHandle,
    pending: tauri::State<'_, PendingUpdate>,
) -> Result<Option<UpdateInfo>, UpdateError> {
    let updater = app.updater().map_err(|e| classify(&e))?;
    let found = updater.check().await.map_err(|e| classify(&e))?;
    let info = found
        .as_ref()
        .map(|u| info_of(&u.version, &u.current_version, u.body.as_deref()));
    *pending.0.lock().unwrap_or_else(|p| p.into_inner()) = found;
    Ok(info)
}

/// Downloads and installs the update the last check found. The app keeps
/// running on the old version until `restart_app`.
#[tauri::command]
#[specta::specta]
pub async fn install_update(pending: tauri::State<'_, PendingUpdate>) -> Result<(), UpdateError> {
    let update = pending.0.lock().unwrap_or_else(|p| p.into_inner()).clone();
    let update = update.ok_or(UpdateError::NothingPending)?;
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|e| classify(&e))?;
    pending.0.lock().unwrap_or_else(|p| p.into_inner()).take();
    Ok(())
}

/// Relaunches the app (after an install).
#[tauri::command]
#[specta::specta]
pub fn restart_app(app: tauri::AppHandle) {
    app.restart();
}

/// The running version.
#[tauri::command]
#[specta::specta]
pub fn app_version(app: tauri::AppHandle) -> String {
    app.package_info().version.to_string()
}

/// Whether the app checks for updates by itself. On unless switched off.
pub fn update_checks_enabled(db: &Db) -> bool {
    db.read(|c| {
        Ok(
            c.query_row("SELECT value FROM setting WHERE key = ?1", [KEY], |r| {
                r.get::<_, String>(0)
            })
            .optional()?,
        )
    })
    .ok()
    .flatten()
    .and_then(|json| serde_json::from_str::<bool>(&json).ok())
    .unwrap_or(true)
}

pub fn set_update_checks_with(db: &Db, enabled: bool) -> Result<(), UpdateError> {
    db.write(|c| {
        c.execute(
            "INSERT INTO setting (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![KEY, serde_json::to_string(&enabled)?],
        )?;
        Ok(())
    })
    .map_err(|_| UpdateError::Database)
}

#[tauri::command]
#[specta::specta]
pub fn get_update_checks(db: tauri::State<'_, Arc<Db>>) -> bool {
    update_checks_enabled(&db)
}

#[tauri::command]
#[specta::specta]
pub fn set_update_checks(db: tauri::State<'_, Arc<Db>>, enabled: bool) -> Result<(), UpdateError> {
    set_update_checks_with(&db, enabled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri_plugin_updater::Error as E;

    fn db(tag: &str) -> Db {
        let dir =
            std::env::temp_dir().join(format!("octoloco-updates-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Db::open(&dir.join("t.db")).unwrap()
    }

    #[test]
    fn notes_are_trimmed_and_blank_ones_dropped() {
        assert_eq!(
            info_of("0.2.0", "0.1.0", Some("  ## v0.2.0\n- a\n "))
                .notes
                .as_deref(),
            Some("## v0.2.0\n- a")
        );
        assert_eq!(info_of("0.2.0", "0.1.0", Some("  \n")).notes, None);
        assert_eq!(info_of("0.2.0", "0.1.0", None).notes, None);
    }

    #[test]
    fn errors_become_codes() {
        assert_eq!(classify(&E::ReleaseNotFound), UpdateError::Unavailable);
        assert_eq!(classify(&E::Network("x".into())), UpdateError::Unavailable);
        assert_eq!(
            classify(&E::SignatureUtf8("x".into())),
            UpdateError::BadSignature
        );
        assert_eq!(classify(&E::BinaryNotFoundInArchive), UpdateError::Install);
    }

    #[test]
    fn automatic_checks_default_on_and_persist() {
        let db = db("flag");
        assert!(update_checks_enabled(&db));
        set_update_checks_with(&db, false).unwrap();
        assert!(!update_checks_enabled(&db));
        set_update_checks_with(&db, true).unwrap();
        assert!(update_checks_enabled(&db));
    }
}
