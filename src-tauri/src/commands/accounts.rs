//! The gh accounts: who is signed in, which extras the user turned on, and
//! which account owns each org. Opt-in: only gh's active account syncs until
//! another is enabled here.

use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use crate::commands::orgs::OrgsError;
use crate::db::{Db, DbError};
use crate::gh::{
    accounts::{account_login_ok, parse_accounts},
    client::GhClient,
    discovery::login_ok,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AccountInfo {
    pub login: String,
    /// gh's active account: always on, no switch.
    pub active: bool,
    /// An extra account the user turned on.
    pub enabled: bool,
    /// Still signed in to gh (a stored account may have been signed out).
    pub signed_in: bool,
    /// Orgs this account owns.
    pub orgs: Vec<String>,
    /// Why the last org lookup as this account failed.
    pub error: Option<OrgsError>,
}

/// The setting that keeps [`AccountInfo::error`], by lower-case login.
const ERRORS_KEY: &str = "account_errors";

/// Which accounts' last org lookup failed, and how.
pub fn account_errors(db: &Db) -> HashMap<String, OrgsError> {
    db.read(|c| {
        use rusqlite::OptionalExtension;
        Ok(c.query_row(
            "SELECT value FROM setting WHERE key = ?1",
            [ERRORS_KEY],
            |r| r.get::<_, String>(0),
        )
        .optional()?)
    })
    .ok()
    .flatten()
    .and_then(|v| serde_json::from_str(&v).ok())
    .unwrap_or_default()
}

/// Records how `login`'s org lookup went; `None` clears an earlier failure.
pub fn set_account_error(db: &Db, login: &str, error: Option<OrgsError>) {
    let mut all = account_errors(db);
    match error {
        Some(e) => all.insert(login.to_ascii_lowercase(), e),
        None => all.remove(&login.to_ascii_lowercase()),
    };
    let Ok(value) = serde_json::to_string(&all) else {
        return;
    };
    let saved = db.write(|c| {
        c.execute(
            "INSERT INTO setting (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [ERRORS_KEY, value.as_str()],
        )?;
        Ok(())
    });
    if let Err(e) = saved {
        tracing::warn!(error = %e, "account errors could not be saved");
    }
}

fn db_err(e: DbError) -> OrgsError {
    OrgsError::from(&e)
}

/// Merges gh's signed-in accounts (`auth status` text, possibly empty) with
/// the stored ones.
pub fn merge_accounts(auth_status: &str, db: &Db) -> Result<Vec<AccountInfo>, OrgsError> {
    let signed = parse_accounts(auth_status);
    let stored = db.list_accounts().map_err(db_err)?;
    let errors = account_errors(db);
    let error_of = |login: &str| errors.get(&login.to_ascii_lowercase()).copied();
    let mut out: Vec<AccountInfo> = signed
        .iter()
        .map(|s| {
            let row = stored
                .iter()
                .find(|r| r.login.eq_ignore_ascii_case(&s.login));
            AccountInfo {
                login: s.login.clone(),
                active: s.active,
                enabled: row.is_some_and(|r| r.enabled),
                signed_in: true,
                orgs: row.map(|r| r.orgs.clone()).unwrap_or_default(),
                error: row.filter(|r| r.enabled).and_then(|_| error_of(&s.login)),
            }
        })
        .collect();
    for r in &stored {
        if !out.iter().any(|a| a.login.eq_ignore_ascii_case(&r.login)) {
            out.push(AccountInfo {
                login: r.login.clone(),
                active: false,
                enabled: r.enabled,
                signed_in: false,
                orgs: r.orgs.clone(),
                error: error_of(&r.login).filter(|_| r.enabled),
            });
        }
    }
    Ok(out)
}

/// Turns an extra account on or off. Only an account gh is signed in to can
/// be turned on (its token is needed to sync it); anything can be turned off.
pub fn set_account_enabled_with(
    db: &Db,
    auth_status: &str,
    login: &str,
    enabled: bool,
) -> Result<(), OrgsError> {
    if !account_login_ok(login) {
        return Err(OrgsError::InvalidLogin);
    }
    if enabled
        && !parse_accounts(auth_status)
            .iter()
            .any(|a| a.login.eq_ignore_ascii_case(login))
    {
        return Err(OrgsError::NotAuthenticated);
    }
    db.set_account_enabled(login, enabled).map_err(db_err)
}

/// Accounts gh knows plus stored ones, with their flags.
#[tauri::command]
#[specta::specta]
pub async fn list_accounts(db: State<'_, Arc<Db>>) -> Result<Vec<AccountInfo>, OrgsError> {
    // A failing `gh auth status` (not signed in) still lists the stored accounts.
    let text = crate::gh::client::RealGhClient
        .auth_status()
        .await
        .unwrap_or_default();
    merge_accounts(&text, &db)
}

/// Turns an extra account on or off (opt-in).
#[tauri::command]
#[specta::specta]
pub async fn set_account_enabled(
    db: State<'_, Arc<Db>>,
    login: String,
    enabled: bool,
) -> Result<(), OrgsError> {
    let text = crate::gh::client::RealGhClient
        .auth_status()
        .await
        .unwrap_or_default();
    set_account_enabled_with(&db, &text, &login, enabled)
}

/// Hands an org to another account, for an org two accounts can both see.
#[tauri::command]
#[specta::specta]
pub fn set_org_account(
    db: State<'_, Arc<Db>>,
    org: String,
    account: String,
) -> Result<(), OrgsError> {
    if !login_ok(&org) || !account_login_ok(&account) {
        return Err(OrgsError::InvalidLogin);
    }
    db.set_org_account(&org, &account).map_err(db_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: &str = "github.com\n  ✓ Logged in to github.com account tom (keyring)\n  - Active account: true\n\n  ✓ Logged in to github.com account tom-work (keyring)\n  - Active account: false\n";

    /// A database in a temp dir, removed when dropped.
    struct TestDb(Db, std::path::PathBuf);
    impl std::ops::Deref for TestDb {
        type Target = Db;
        fn deref(&self) -> &Db {
            &self.0
        }
    }
    impl Drop for TestDb {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.1);
        }
    }
    fn db() -> TestDb {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("octoloco-acc-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TestDb(Db::open(&dir.join("t.db")).unwrap(), dir)
    }

    #[test]
    fn opt_in_defaults_to_off_and_lists_every_signed_in_account() {
        let db = db();
        let got = merge_accounts(TWO, &db).unwrap();
        assert_eq!(got.len(), 2);
        assert!(got[0].active && !got[0].enabled);
        assert!(!got[1].active && !got[1].enabled && got[1].signed_in);
    }

    #[test]
    fn enabling_needs_a_signed_in_account_and_disabling_turns_its_orgs_off() {
        let db = db();
        assert_eq!(
            set_account_enabled_with(&db, TWO, "stranger", true),
            Err(OrgsError::NotAuthenticated)
        );
        assert_eq!(
            set_account_enabled_with(&db, TWO, "bad;login", true),
            Err(OrgsError::InvalidLogin)
        );
        set_account_enabled_with(&db, TWO, "tom-work", true).unwrap();
        db.upsert_viewer_orgs("tom-work", &["corp"]).unwrap();
        db.set_org_enabled("corp", true).unwrap();
        assert!(merge_accounts(TWO, &db).unwrap()[1].enabled);
        set_account_enabled_with(&db, TWO, "tom-work", false).unwrap();
        let orgs = db.list_orgs().unwrap();
        assert!(!orgs[0].enabled, "its orgs go off with it");
    }

    #[test]
    fn a_stored_account_that_signed_out_is_still_listed() {
        let db = db();
        set_account_enabled_with(&db, TWO, "tom-work", true).unwrap();
        let only_tom = "  ✓ Logged in to github.com account tom (keyring)\n";
        let got = merge_accounts(only_tom, &db).unwrap();
        let work = got.iter().find(|a| a.login == "tom-work").unwrap();
        assert!(work.enabled && !work.signed_in);
    }

    #[test]
    fn one_account_per_org_and_the_user_can_hand_one_over() {
        let db = db();
        db.upsert_viewer_orgs("tom", &["acme", "shared"]).unwrap();
        // The second account sees "shared" too, but the first holds it.
        assert_eq!(
            db.upsert_viewer_orgs("tom-work", &["corp", "shared"])
                .unwrap(),
            1
        );
        let owners = |db: &TestDb| {
            db.list_accounts()
                .unwrap()
                .into_iter()
                .map(|a| (a.login, a.orgs))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            owners(&db),
            vec![
                ("tom".into(), vec!["acme".into(), "shared".into()]),
                ("tom-work".into(), vec!["corp".into()]),
            ]
        );
        db.set_org_enabled("shared", true).unwrap();
        db.set_org_account("shared", "tom-work").unwrap();
        assert_eq!(
            owners(&db)[1].1,
            vec!["corp".to_string(), "shared".to_string()]
        );
        // Handed over: off until the user turns it on as the new owner.
        assert!(
            !db.list_orgs()
                .unwrap()
                .iter()
                .find(|o| o.login == "shared")
                .unwrap()
                .enabled
        );
        assert!(db.set_org_account("nope", "tom").is_err());
    }
}

#[cfg(test)]
mod error_tests {
    use super::*;

    #[test]
    fn u57_a_failed_org_lookup_shows_on_its_enabled_account_until_it_works() {
        let dir = std::env::temp_dir().join(format!("octoloco-accerr-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Db::open(&dir.join("t.db")).unwrap();
        db.set_account_enabled("Work", true).unwrap();
        set_account_error(&db, "Work", Some(OrgsError::Forbidden));
        let error = |db: &Db| merge_accounts("", db).unwrap()[0].error;
        assert_eq!(error(&db), Some(OrgsError::Forbidden));
        set_account_error(&db, "work", None);
        assert_eq!(error(&db), None);
        drop(db);
        let _ = std::fs::remove_dir_all(dir);
    }
}
