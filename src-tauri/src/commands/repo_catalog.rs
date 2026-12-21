//! Repo catalog refresh: every repo of every enabled org is stored, so the
//! Repos view can offer Clone for repos that have no open PR. Runs after a
//! sync run, at most once per [`MIN_GAP`]; a failing org is skipped and the
//! others still refresh. PR sync never depends on it.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::commands::routing::ClientSource;
use crate::db::{Db, discovery::RepoRow};
use crate::gh::client::GhClient;
use crate::gh::repos::org_repos;
use crate::sync::discovery::enabled_orgs;

/// Repo lists change rarely; refresh at most this often.
pub const MIN_GAP: Duration = Duration::from_secs(6 * 3600);

/// Refreshes one org's catalog as `c`; true when it was stored.
async fn refresh_org<C: GhClient>(
    c: &C,
    db: &Db,
    org: &crate::sync::discovery::EnabledOrg,
) -> bool {
    let Ok(all) = org_repos(c, &org.login).await else {
        return false;
    };
    let rows: Vec<RepoRow> = all
        .into_iter()
        .filter(|r| r.owner.eq_ignore_ascii_case(&org.login))
        .map(|r| RepoRow {
            node_id: r.node_id,
            full_name: format!("{}/{}", r.owner, r.name),
            name: r.name,
            default_branch: r.default_branch,
            is_archived: r.is_archived,
        })
        .collect();
    db.upsert_repo_catalog(org.id, &rows).is_ok()
}

/// Refreshes every enabled org's catalog with one client; returns how many
/// orgs succeeded.
pub async fn refresh_catalog<C: GhClient>(c: &C, db: &Db) -> usize {
    let Ok(orgs) = enabled_orgs(db) else { return 0 };
    let mut ok = 0;
    for org in orgs {
        if refresh_org(c, db, &org).await {
            ok += 1;
        }
    }
    ok
}

/// [`refresh_catalog`] with each org read as the account that owns it.
pub async fn refresh_catalog_routed<S: ClientSource>(src: &S, db: &Db) -> usize {
    let Ok(orgs) = enabled_orgs(db) else { return 0 };
    let mut ok = 0;
    let active = crate::commands::routing::active_login(src).await;
    for org in orgs {
        let done = match db.org_account(org.id) {
            Ok(Some((_, login, true))) => match src.for_account(&login).await {
                Ok(c) => refresh_org(&c, db, &org).await,
                Err(_) => false,
            },
            Ok(Some((_, login, false))) => {
                match crate::commands::routing::client_for_unenabled(src, active.as_deref(), &login)
                    .await
                {
                    Ok(c) => refresh_org(&c, db, &org).await,
                    Err(_) => false,
                }
            }
            _ => refresh_org(&src.primary(), db, &org).await,
        };
        if done {
            ok += 1;
        }
    }
    ok
}

/// When the catalog was last refreshed in this process.
#[derive(Default)]
pub struct CatalogClock(Mutex<Option<Instant>>);

impl CatalogClock {
    /// True when a refresh is due now; marks it started.
    pub fn due(&self) -> bool {
        let mut g = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_some_and(|t| t.elapsed() < MIN_GAP) {
            return false;
        }
        *g = Some(Instant::now());
        true
    }

    /// Forget the stamp so the next run refreshes (an org was just enabled).
    pub fn reset(&self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gh::error::GhError;
    use serde_json::{Value, json};

    struct Fake {
        pages: Vec<Value>,
        fail: bool,
        calls: Mutex<Vec<String>>,
    }
    impl GhClient for Fake {
        async fn auth_status(&self) -> Result<String, GhError> {
            Err(GhError::Parse("unused".into()))
        }
        async fn viewer(&self) -> Result<Value, GhError> {
            Err(GhError::Parse("unused".into()))
        }
        async fn graphql(&self, _q: &str, vars: &[(&str, &str)]) -> Result<Value, GhError> {
            let mut c = self.calls.lock().unwrap();
            c.push(
                vars.iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join(","),
            );
            if self.fail {
                return Err(GhError::Forbidden("no".into()));
            }
            Ok(self.pages[c.len() - 1].clone())
        }
        async fn rate_limit(&self) -> Result<Value, GhError> {
            Err(GhError::Parse("unused".into()))
        }
        async fn my_teams(&self, _p: u32) -> Result<Value, GhError> {
            Err(GhError::Parse("unused".into()))
        }
    }

    fn page(names: &[&str], next: Option<&str>) -> Value {
        let nodes: Vec<Value> = names
            .iter()
            .map(|n| json!({"id": format!("R_{n}"), "name": n, "isArchived": false, "defaultBranchRef": {"name": "main"}, "owner": {"login": "acme"}}))
            .collect();
        json!({"data": {"repositoryOwner": {"repositories": {"pageInfo": {"hasNextPage": next.is_some(), "endCursor": next}, "nodes": nodes}}}})
    }

    fn db_with_org() -> (Db, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("octoloco-catalog-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path =
            dir.join(format!("{:?}.db", std::thread::current().id()).replace(['(', ')'], ""));
        let _ = std::fs::remove_file(&path);
        let db = Db::open(&path).unwrap();
        db.write(|c| {
            c.execute("INSERT INTO account (id, login) VALUES (1, 'me')", [])?;
            c.execute(
                "INSERT INTO org (id, account_id, login, enabled) VALUES (1, 1, 'acme', 1)",
                [],
            )?;
            Ok(())
        })
        .unwrap();
        (db, path)
    }

    fn names(db: &Db) -> Vec<String> {
        db.read(|c| {
            let mut s = c.prepare("SELECT full_name FROM repo ORDER BY full_name")?;
            Ok(s.query_map([], |r| r.get(0))?
                .collect::<Result<Vec<String>, _>>()?)
        })
        .unwrap()
    }

    #[tokio::test]
    async fn every_page_of_every_repo_is_stored_including_repos_without_prs() {
        let (db, path) = db_with_org();
        let c = Fake {
            pages: vec![
                page(&["api", "web"], Some("cGFnZTI=")),
                page(&["zeta"], None),
            ],
            fail: false,
            calls: Mutex::default(),
        };
        assert_eq!(refresh_catalog(&c, &db).await, 1);
        assert_eq!(names(&db), ["acme/api", "acme/web", "acme/zeta"]);
        assert_eq!(
            c.calls.lock().unwrap().as_slice(),
            ["org=acme", "org=acme,after=cGFnZTI="]
        );
        // A second refresh is idempotent.
        let c2 = Fake {
            pages: vec![page(&["api", "web", "zeta"], None)],
            fail: false,
            calls: Mutex::default(),
        };
        refresh_catalog(&c2, &db).await;
        assert_eq!(names(&db).len(), 3);
        let _ = std::fs::remove_file(path);
    }

    #[tokio::test]
    async fn a_failing_org_stores_nothing_and_changes_nothing() {
        let (db, path) = db_with_org();
        let c = Fake {
            pages: vec![],
            fail: true,
            calls: Mutex::default(),
        };
        assert_eq!(refresh_catalog(&c, &db).await, 0);
        assert!(names(&db).is_empty());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn the_clock_allows_one_refresh_per_gap_until_reset() {
        let c = CatalogClock::default();
        assert!(c.due());
        assert!(!c.due());
        c.reset();
        assert!(c.due());
    }
}
