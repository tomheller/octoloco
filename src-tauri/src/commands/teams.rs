//! My teams, per account: a review request to a team counts as mine only for
//! an account that belongs to it. Refreshed before a sync run, at most once a
//! day (H5), each account read with its own token; a failing account keeps
//! the teams it had.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::commands::routing::{ClientSource, active_login, primary_may_serve};
use crate::db::{Db, writers::MyTeamRow};
use crate::gh::check::{GhCache, MyTeam, RateSample, refresh_my_teams};
use crate::inbox::store::stored_me;

/// Teams change rarely; refresh at most this often.
pub const TEAMS_GAP: Duration = Duration::from_secs(24 * 3600);

/// Stores one account's teams.
struct AccountCache<'a> {
    db: &'a Db,
    login: &'a str,
    stored: bool,
}

impl GhCache for AccountCache<'_> {
    fn replace_my_teams(&mut self, teams: &[MyTeam]) {
        let rows: Vec<MyTeamRow> = teams
            .iter()
            .map(|t| MyTeamRow {
                org_login: t.org_login.clone(),
                team_slug: t.team_slug.clone(),
            })
            .collect();
        self.stored = self.db.replace_account_teams(self.login, &rows).is_ok();
    }
    fn log_rate_limits(&mut self, _samples: &[RateSample]) {}
}

/// Refreshes the teams of every account that can be read now; returns how
/// many accounts were stored. An enabled extra uses its own token; the other
/// accounts are read with gh's active account, only when that is theirs.
pub async fn refresh_teams_routed<S: ClientSource>(src: &S, db: &Db) -> usize {
    let Ok(accounts) = db.list_accounts() else {
        return 0;
    };
    let active = active_login(src).await;
    let me = db.read(stored_me).ok().flatten();
    let mut ok = 0;
    for a in accounts {
        let mut cache = AccountCache {
            db,
            login: &a.login,
            stored: false,
        };
        let fetched = if a.enabled {
            match src.for_account(&a.login).await {
                Ok(c) => refresh_my_teams(&c, &mut cache).await.is_ok(),
                Err(_) => false,
            }
        } else {
            // With the active account unknown, the stored "me" is the one gh serves.
            let mine = match (&active, &me) {
                (Some(_), _) => primary_may_serve(active.as_deref(), &a.login),
                (None, Some(m)) => m.eq_ignore_ascii_case(&a.login),
                (None, None) => true,
            };
            if mine {
                refresh_my_teams(&src.primary(), &mut cache).await.is_ok()
            } else if active.is_some() {
                // gh is active as someone else: read this account with its own token.
                match src.for_account(&a.login).await {
                    Ok(c) => refresh_my_teams(&c, &mut cache).await.is_ok(),
                    Err(_) => false,
                }
            } else {
                false
            }
        };
        if fetched && cache.stored {
            ok += 1;
        }
    }
    ok
}

/// When the teams were last refreshed in this process.
#[derive(Default)]
pub struct TeamsClock(Mutex<Option<Instant>>);

impl TeamsClock {
    /// True when a refresh is due now; marks it started.
    pub fn due(&self) -> bool {
        let mut g = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_some_and(|t| t.elapsed() < TEAMS_GAP) {
            return false;
        }
        *g = Some(Instant::now());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gh::{client::GhClient, error::GhError};
    use serde_json::{Value, json};
    use std::sync::Arc;

    #[derive(Clone)]
    struct Fake {
        who: String,
        teams: Value,
        auth: Option<String>,
        log: Arc<Mutex<Vec<String>>>,
    }
    impl GhClient for Fake {
        async fn auth_status(&self) -> Result<String, GhError> {
            self.auth.clone().ok_or(GhError::Network("x".into()))
        }
        async fn viewer(&self) -> Result<Value, GhError> {
            Err(GhError::Network("x".into()))
        }
        async fn graphql(&self, _q: &str, _v: &[(&str, &str)]) -> Result<Value, GhError> {
            Err(GhError::Network("x".into()))
        }
        async fn rate_limit(&self) -> Result<Value, GhError> {
            Err(GhError::Network("x".into()))
        }
        async fn my_teams(&self, _p: u32) -> Result<Value, GhError> {
            self.log.lock().unwrap().push(self.who.clone());
            Ok(self.teams.clone())
        }
    }
    struct Src {
        active: Option<&'static str>,
        log: Arc<Mutex<Vec<String>>>,
    }
    impl ClientSource for Src {
        type Client = Fake;
        fn primary(&self) -> Fake {
            Fake {
                who: "primary".into(),
                teams: json!([{"slug": "core", "organization": {"login": "acme"}}]),
                auth: self.active.map(|a| {
                    format!("  ✓ Logged in to github.com account {a} (keyring)\n  - Active account: true\n")
                }),
                log: self.log.clone(),
            }
        }
        async fn for_account(&self, login: &str) -> Result<Fake, GhError> {
            Ok(Fake {
                who: login.into(),
                teams: json!([{"slug": "ops", "organization": {"login": "corp"}}]),
                auth: None,
                log: self.log.clone(),
            })
        }
    }

    fn db(tag: &str) -> (Db, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("octoloco-teams-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = Db::open(&dir.join("t.db")).unwrap();
        db.write(|c| {
            c.execute_batch(
                "INSERT INTO account (id, login, enabled) VALUES (1, 'tom', 0), (2, 'tom-work', 1);
                 INSERT INTO me (id, login) VALUES (1, 'tom');",
            )?;
            Ok(())
        })
        .unwrap();
        (db, dir)
    }

    fn teams_of(db: &Db, login: &str) -> Vec<String> {
        db.read(|c| {
            Ok(crate::inbox::store::load_me(c, login)
                .map(|m| m.teams)
                .unwrap_or_default())
        })
        .unwrap()
    }

    #[tokio::test]
    async fn each_account_gets_only_its_own_teams() {
        let (db, dir) = db("own");
        let log: Arc<Mutex<Vec<String>>> = Default::default();
        let n = refresh_teams_routed(
            &Src {
                active: Some("tom"),
                log: log.clone(),
            },
            &db,
        )
        .await;
        assert_eq!(n, 2);
        assert_eq!(teams_of(&db, "tom"), vec!["acme/core"]);
        assert_eq!(teams_of(&db, "tom-work"), vec!["corp/ops"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn after_a_gh_switch_the_old_account_is_read_with_its_own_token_not_the_new_ones() {
        let (db, dir) = db("switch");
        let log: Arc<Mutex<Vec<String>>> = Default::default();
        // gh is now active as someone else: tom (not an extra) is read as tom, never as someone else.
        let n = refresh_teams_routed(
            &Src {
                active: Some("someone"),
                log: log.clone(),
            },
            &db,
        )
        .await;
        assert_eq!(n, 2, "stored accounts");
        let who = log.lock().unwrap().clone();
        assert!(!who.contains(&"primary".to_string()), "{who:?}");
        assert!(who.contains(&"tom".to_string()), "{who:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_clock_allows_one_refresh_a_day() {
        let c = TeamsClock::default();
        assert!(c.due());
        assert!(!c.due());
    }
}
