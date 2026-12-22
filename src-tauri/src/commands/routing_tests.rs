//! Each sync step runs as the account that owns the data. Two accounts:
//! `tom` (primary, not enabled as an extra) owns acme/PR1, and the enabled
//! extra `tom-work` owns corp/PR2. A fake client source records which
//! account made each call, so a call with the wrong account fails a test.

use std::sync::{Arc, Mutex};

use serde_json::Value;

use super::routing::*;
use crate::commands::sync::{DetailSyncer, OrgSyncer};
use crate::db::Db;
use crate::gh::{client::GhClient, error::GhError};
use crate::sync::discovery::enabled_orgs;

type Log = Arc<Mutex<Vec<(String, String)>>>;

#[derive(Clone)]
struct Fake {
    who: String,
    log: Log,
    /// What `gh auth status` prints; `None` fails (active account unknown).
    auth: Option<String>,
}

impl Fake {
    fn note(&self, what: String) -> GhError {
        self.log.lock().unwrap().push((self.who.clone(), what));
        // Calls fail on purpose: only who made them matters here.
        GhError::Network("fake".into())
    }
}

impl GhClient for Fake {
    async fn auth_status(&self) -> Result<String, GhError> {
        // Not logged: only the data calls matter to the routing assertions.
        self.auth.clone().ok_or(GhError::Network("fake".into()))
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        Err(self.note("viewer".into()))
    }
    async fn graphql(&self, q: &str, v: &[(&str, &str)]) -> Result<Value, GhError> {
        Err(self.note(format!("{q} {v:?}")))
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        Err(self.note("rate".into()))
    }
    async fn my_teams(&self, _p: u32) -> Result<Value, GhError> {
        Err(self.note("teams".into()))
    }
}

struct Src {
    log: Log,
    unreachable: Vec<&'static str>,
    /// The login `gh auth status` reports as active, if known.
    active: Option<&'static str>,
}

impl Src {
    fn auth(&self) -> Option<String> {
        self.active.map(|a| {
            format!("  ✓ Logged in to github.com account {a} (keyring)\n  - Active account: true\n")
        })
    }
}

impl ClientSource for Src {
    type Client = Fake;
    fn primary(&self) -> Fake {
        Fake {
            who: "primary".into(),
            log: self.log.clone(),
            auth: self.auth(),
        }
    }
    async fn for_account(&self, login: &str) -> Result<Fake, GhError> {
        if self.unreachable.contains(&login) {
            return Err(GhError::NotAuthenticated);
        }
        Ok(Fake {
            who: login.into(),
            log: self.log.clone(),
            auth: None,
        })
    }
}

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

fn fixture(tag: &str) -> TestDb {
    let dir = std::env::temp_dir().join(format!("octoloco-route-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("t.db")).unwrap();
    db.write(|c| {
        c.execute_batch(
            "INSERT INTO account (id, login, enabled) VALUES (1, 'tom', 0), (2, 'tom-work', 1);
             INSERT INTO org (id, account_id, login, enabled) VALUES (1, 1, 'acme', 1), (2, 2, 'corp', 1);
             INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'r', 'acme/r'), (2, 2, 'r', 'corp/r');
             INSERT INTO pull_request (node_id, repo_id, number, title, url, author_login, state,
                 created_at, remote_updated_at, summary_fetched_at)
               VALUES ('PR_AAAA', 1, 1, 't', 'u', 'tom', 'OPEN', 't', 't', 't'),
                      ('PR_BBBB', 2, 1, 't', 'u', 'tom-work', 'OPEN', 't', 't', 't');",
        )?;
        Ok(())
    })
    .unwrap();
    TestDb(db, dir)
}

fn calls(log: &Log) -> Vec<(String, String)> {
    log.lock().unwrap().clone()
}

#[tokio::test]
async fn each_org_is_synced_as_its_own_account() {
    let db = fixture("orgs");
    let log: Log = Default::default();
    let r = Routed(Src {
        log: log.clone(),
        unreachable: vec![],
        active: None,
    });
    for org in enabled_orgs(&db).unwrap() {
        let _ = r.sync_org(&db, &org).await;
    }
    let who: Vec<(String, bool)> = calls(&log)
        .into_iter()
        .map(|(w, q)| (w, q.contains("org:acme") || q.contains("acme")))
        .collect();
    // acme went out as the primary, corp as tom-work, never the other way.
    assert!(who.iter().any(|(w, acme)| w == "primary" && *acme));
    assert!(
        who.iter().all(|(w, acme)| (w == "primary") == *acme),
        "{who:?}"
    );
    assert!(who.iter().any(|(w, _)| w == "tom-work"));
}

#[tokio::test]
async fn detail_fetches_each_prs_by_its_own_account() {
    let db = fixture("detail");
    let log: Log = Default::default();
    let r = Routed(Src {
        log: log.clone(),
        unreachable: vec![],
        active: None,
    });
    let _ = r.sync_details(&db, "2026-01-01T00:00:00Z").await.unwrap();
    for (who, what) in calls(&log) {
        match who.as_str() {
            "primary" => assert!(
                what.contains("PR_AAAA") && !what.contains("PR_BBBB"),
                "{what}"
            ),
            "tom-work" => assert!(
                what.contains("PR_BBBB") && !what.contains("PR_AAAA"),
                "{what}"
            ),
            other => panic!("unexpected account {other}"),
        }
    }
    let who: Vec<String> = calls(&log).into_iter().map(|(w, _)| w).collect();
    assert!(who.contains(&"primary".to_string()) && who.contains(&"tom-work".to_string()));
}

#[tokio::test]
async fn an_account_whose_token_cannot_be_read_is_skipped_not_run_as_another() {
    let db = fixture("token");
    let log: Log = Default::default();
    let r = Routed(Src {
        log: log.clone(),
        unreachable: vec!["tom-work"],
        active: None,
    });
    let run = r.sync_details(&db, "2026-01-01T00:00:00Z").await.unwrap();
    // The primary's PRs still synced; tom-work's were never fetched with its token missing.
    assert!(calls(&log).iter().all(|(w, _)| w == "primary"));
    assert!(
        run.batches
            .iter()
            .any(|b| b.ids.is_empty() && b.result.is_err())
    );
    // And the org of the unreachable account fails with NotAuthenticated, not a wrong-account call.
    let org = enabled_orgs(&db)
        .unwrap()
        .into_iter()
        .find(|o| o.login == "corp")
        .unwrap();
    let err = r.sync_org(&db, &org).await.unwrap_err();
    assert!(
        err.to_string().contains("authenticated")
            || format!("{err:?}").contains("NotAuthenticated")
    );
}

#[test]
fn scopes_split_prs_between_the_primary_and_each_extra() {
    use crate::sync::scope::{Scope, covers};
    let db = fixture("scope");
    db.read(|c| {
        assert!(covers(c, Scope::Primary, "PR_AAAA")? && !covers(c, Scope::Primary, "PR_BBBB")?);
        assert!(
            covers(c, Scope::Account(2), "PR_BBBB")? && !covers(c, Scope::Account(2), "PR_AAAA")?
        );
        assert!(covers(c, Scope::All, "PR_AAAA")? && covers(c, Scope::All, "PR_BBBB")?);
        Ok(())
    })
    .unwrap();
    // Turning the extra off hands its PRs back to the primary scope.
    db.write(|c| {
        c.execute("UPDATE account SET enabled = 0", [])?;
        Ok(())
    })
    .unwrap();
    db.read(|c| {
        assert!(covers(c, Scope::Primary, "PR_BBBB")? && !covers(c, Scope::Account(2), "PR_BBBB")?);
        Ok(())
    })
    .unwrap();
}

#[tokio::test]
async fn the_sweep_run_row_keeps_the_first_failure_across_accounts() {
    use crate::commands::sync::SweepSyncer;
    use crate::sync::sweep::SWEEP_RUN_SCOPE;
    let db = fixture("sweeprow");
    // Only the extra account's PR is absent from its org's successful discovery.
    db.write(|c| {
        c.execute_batch(
            "INSERT INTO sync_state (scope, last_started, last_success) VALUES
               ('discovery:acme', '2026-02-01T00:00:00Z', '2026-02-01T00:00:01Z'),
               ('discovery:corp', '2026-02-01T00:00:00Z', '2026-02-01T00:00:01Z');
             UPDATE pull_request SET summary_fetched_at = '2026-01-01T00:00:00Z' WHERE node_id = 'PR_BBBB';",
        )?;
        Ok(())
    })
    .unwrap();
    // The primary has nothing to sweep and tom-work cannot be reached: before the
    // fix nothing was recorded at all, so the run looked clean.
    let log: Log = Default::default();
    let r = Routed(Src {
        log,
        unreachable: vec!["tom-work"],
        active: None,
    });
    let run = r.sweep(&db, "2026-02-02T00:00:00Z").await.unwrap();
    assert!(run.batches.iter().any(|b| b.result.is_err()));
    let row = crate::commands::sync::read_sync_state(&db, SWEEP_RUN_SCOPE)
        .unwrap()
        .unwrap();
    assert!(row.last_error.is_some(), "the failure is recorded: {row:?}");
}

#[tokio::test]
async fn after_a_gh_auth_switch_the_old_account_is_read_with_its_own_token() {
    use crate::sync::scope::{Scope, covers};
    let db = fixture("switch");
    // gh is now active as someone else; tom (not an enabled extra) owns acme/PR_AAAA.
    db.write(|c| {
        c.execute_batch("INSERT INTO account (id, login) VALUES (3, 'someone-else');")?;
        Ok(())
    })
    .unwrap();
    let log: Log = Default::default();
    let r = Routed(Src {
        log: log.clone(),
        unreachable: vec![],
        active: Some("someone-else"),
    });
    // acme is tom's org: read as tom, never with the current gh account.
    let acme = enabled_orgs(&db)
        .unwrap()
        .into_iter()
        .find(|o| o.login == "acme")
        .unwrap();
    let _ = r.sync_org(&db, &acme).await;
    assert!(calls(&log).iter().any(|(w, _)| w == "tom"));
    assert!(
        calls(&log).iter().all(|(w, _)| w != "primary"),
        "{:?}",
        calls(&log)
    );
    // Detail reads tom's PR as tom, and never with the primary client.
    let _ = r.sync_details(&db, "2026-01-01T00:00:00Z").await.unwrap();
    assert!(
        calls(&log)
            .iter()
            .any(|(w, what)| w == "tom" && what.contains("PR_AAAA")),
        "{:?}",
        calls(&log)
    );
    assert!(
        calls(&log)
            .iter()
            .all(|(w, what)| w != "primary" || !what.contains("PR_AAAA"))
    );
    // The scope itself: only the active account's PRs, and never an enabled extra's.
    db.read(|c| {
        assert!(!covers(c, Scope::ActiveOnly(3), "PR_AAAA")?);
        assert!(covers(c, Scope::ActiveOnly(1), "PR_AAAA")?);
        assert!(
            !covers(c, Scope::ActiveOnly(2), "PR_BBBB")?,
            "an enabled extra is served by its own token"
        );
        Ok(())
    })
    .unwrap();
}

#[tokio::test]
async fn an_inactive_account_that_is_not_logged_in_is_skipped_never_run_as_the_active_one() {
    let db = fixture("switch-nologin");
    let log: Log = Default::default();
    let r = Routed(Src {
        log: log.clone(),
        unreachable: vec!["tom"],
        active: Some("tom-work"),
    });
    let acme = enabled_orgs(&db)
        .unwrap()
        .into_iter()
        .find(|o| o.login == "acme")
        .unwrap();
    assert!(r.sync_org(&db, &acme).await.is_err());
    let run = r.sync_details(&db, "2026-01-01T00:00:00Z").await.unwrap();
    assert!(
        calls(&log).iter().all(|(w, _)| w != "primary"),
        "{:?}",
        calls(&log)
    );
    assert!(
        run.batches.iter().any(|b| b.result.is_err()),
        "the unreadable account is reported"
    );
}

struct NoEvents;
impl crate::events::EventSink for NoEvents {
    fn emit<E: tauri_specta::Event + serde::Serialize + Clone>(&self, _: &E) {}
}
async fn read_catalog(src: &Src, db: &Db) -> usize {
    let state = crate::commands::repo_catalog::CatalogState::default();
    crate::commands::repo_catalog::refresh_catalog(src, db, &state, false, &NoEvents).await
}

#[tokio::test]
async fn the_repo_catalog_reads_the_main_account_when_gh_is_active_as_another() {
    let db = fixture("catalog-switch");
    let log: Log = Default::default();
    let src = Src {
        log: log.clone(),
        unreachable: vec![],
        active: Some("tom-work"),
    };
    let _ = read_catalog(&src, &db).await;
    let who: Vec<String> = calls(&log).into_iter().map(|(w, _)| w).collect();
    assert!(who.iter().any(|w| w == "tom"), "{who:?}");
    assert!(who.iter().any(|w| w == "tom-work"), "{who:?}");
    assert!(who.iter().all(|w| w != "primary"), "{who:?}");
    // And an account that cannot be read is skipped, not served by the active one.
    let log: Log = Default::default();
    let src = Src {
        log: log.clone(),
        unreachable: vec!["tom"],
        active: Some("tom-work"),
    };
    let _ = read_catalog(&src, &db).await;
    assert!(
        calls(&log)
            .iter()
            .all(|(w, _)| w != "primary" && w != "tom")
    );
}

#[tokio::test]
async fn when_gh_is_active_as_the_orgs_account_it_syncs_as_before() {
    let db = fixture("active-ok");
    let log: Log = Default::default();
    let r = Routed(Src {
        log: log.clone(),
        unreachable: vec![],
        active: Some("tom"),
    });
    let acme = enabled_orgs(&db)
        .unwrap()
        .into_iter()
        .find(|o| o.login == "acme")
        .unwrap();
    let _ = r.sync_org(&db, &acme).await;
    assert!(calls(&log).iter().any(|(w, _)| w == "primary"));
}
