//! Repo catalog refresh: every repo of every enabled org is stored, so the
//! Repos view can offer Clone for repos that have no open PR. Runs after a
//! sync run and when the Repos view opens. Each org keeps its own clock: a
//! loaded org waits [`MIN_GAP`], a failed one [`RETRY_GAP`], and one that was
//! just enabled is read at once. A failing org never stops the others, and its
//! reason is kept for the view. PR sync never depends on any of it.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;
use tauri_specta::Event;

use crate::commands::orgs::OrgsError;
use crate::commands::routing::{ClientSource, SystemClients, active_login, client_for_unenabled};
use crate::db::{Db, discovery::RepoRow};
use crate::events::{EventSink, SyncErrorCode, TauriSink};
use crate::gh::client::GhClient;
use crate::gh::repos::{contributed_repos, org_repos};
use crate::sync::discovery::{EnabledOrg, enabled_orgs};

/// Repo lists change rarely; re-read a loaded org at most this often.
pub const MIN_GAP: Duration = Duration::from_secs(6 * 3600);
/// An org whose last read failed is tried again after this long.
pub const RETRY_GAP: Duration = Duration::from_secs(5 * 60);

/// Where one org's repo list stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum CatalogStatus {
    /// Not read since the app started; repos from an earlier run still show.
    NotLoaded,
    Loading,
    Loaded,
    Failed,
}

/// One stored org as the Repos view shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct RepoOrg {
    pub login: String,
    pub enabled: bool,
    pub status: CatalogStatus,
    /// Why the last read failed; only with `Failed`.
    pub error: Option<SyncErrorCode>,
}

/// `repos://catalog`: an org's repo list started loading, was stored or
/// failed. The view re-reads the repos and orgs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "repos://catalog")]
pub struct RepoCatalogChanged {
    pub org: String,
    pub status: CatalogStatus,
}

#[derive(Debug, Clone, Copy)]
enum Entry {
    Loading,
    Done(Instant, Option<SyncErrorCode>),
}

/// The per-org clocks and last results, for this process.
#[derive(Default)]
pub struct CatalogState(Mutex<HashMap<i64, Entry>>);

impl CatalogState {
    fn lock(&self) -> MutexGuard<'_, HashMap<i64, Entry>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Marks `org` as loading when it is due at `now` (always, with `force`);
    /// false when it is not due or another refresh is reading it already.
    fn begin(&self, org: i64, now: Instant, force: bool) -> bool {
        let mut g = self.lock();
        let due = match g.get(&org) {
            None => true,
            Some(Entry::Loading) => false,
            Some(Entry::Done(at, error)) => {
                let gap = if error.is_some() { RETRY_GAP } else { MIN_GAP };
                force || now.saturating_duration_since(*at) >= gap
            }
        };
        if due {
            g.insert(org, Entry::Loading);
        }
        due
    }

    fn finish(&self, org: i64, now: Instant, error: Option<SyncErrorCode>) {
        self.lock().insert(org, Entry::Done(now, error));
    }

    fn status(&self, org: i64) -> (CatalogStatus, Option<SyncErrorCode>) {
        match self.lock().get(&org) {
            None => (CatalogStatus::NotLoaded, None),
            Some(Entry::Loading) => (CatalogStatus::Loading, None),
            Some(Entry::Done(_, None)) => (CatalogStatus::Loaded, None),
            Some(Entry::Done(_, Some(e))) => (CatalogStatus::Failed, Some(*e)),
        }
    }
}

/// Reads one org's repos as `c` and stores them.
async fn refresh_org<C: GhClient>(
    c: &C,
    db: &Db,
    org: &EnabledOrg,
    seen: &mut Contributed,
    account: &str,
) -> Result<(), SyncErrorCode> {
    let all = org_repos(c, &org.login)
        .await
        .map_err(|e| SyncErrorCode::from(&e))?;
    let pushed: Vec<(String, Option<String>)> = all
        .iter()
        .map(|r| (r.node_id.clone(), r.pushed_at.clone()))
        .collect();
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
    db.upsert_repo_catalog(org.id, &rows)
        .map_err(|_| SyncErrorCode::Database)?;
    // Only a filter and a sort order hang on this: a failure keeps the old
    // marks and the repo list still counts as read.
    if !seen.contains_key(account) {
        let found = contributed_repos(c).await;
        if let Err(e) = &found {
            tracing::warn!(
                code = SyncErrorCode::from(e).as_str(),
                "contributed repos could not be read"
            );
        }
        seen.insert(account.to_string(), found.ok());
    }
    let contributed = seen.get(account).and_then(Option::as_ref);
    db.set_repo_activity(org.id, &pushed, contributed)
        .map_err(|_| SyncErrorCode::Database)
}

/// Each account's contributed repos, read once per refresh; `None` if it failed.
type Contributed = HashMap<String, Option<HashSet<String>>>;

/// [`refresh_org`] with the org read as the account that owns it.
async fn refresh_org_routed<S: ClientSource>(
    src: &S,
    db: &Db,
    active: Option<&str>,
    org: &EnabledOrg,
    seen: &mut Contributed,
) -> Result<(), SyncErrorCode> {
    let owner = db
        .org_account(org.id)
        .map_err(|_| SyncErrorCode::Database)?;
    let account = owner.as_ref().map(|o| o.1.clone()).unwrap_or_default();
    let client = match owner {
        Some((_, login, true)) => src.for_account(&login).await,
        Some((_, login, false)) => client_for_unenabled(src, active, &login).await,
        None => Ok(src.primary()),
    }
    .map_err(|e| SyncErrorCode::from(&e))?;
    refresh_org(&client, db, org, seen, &account).await
}

/// Refreshes every enabled org that is due (all of them with `force`), each
/// as the account that owns it, and announces every step on `sink`. Returns
/// how many orgs were stored.
pub async fn refresh_catalog<S: ClientSource, K: EventSink>(
    src: &S,
    db: &Db,
    state: &CatalogState,
    force: bool,
    sink: &K,
) -> usize {
    let Ok(orgs) = enabled_orgs(db) else { return 0 };
    let due: Vec<EnabledOrg> = orgs
        .into_iter()
        .filter(|o| state.begin(o.id, Instant::now(), force))
        .collect();
    if due.is_empty() {
        return 0;
    }
    let emit = |org: &EnabledOrg| {
        sink.emit(&RepoCatalogChanged {
            org: org.login.clone(),
            status: state.status(org.id).0,
        });
    };
    due.iter().for_each(emit);
    let active = active_login(src).await;
    let mut ok = 0;
    let mut seen = Contributed::new();
    for org in &due {
        let result = refresh_org_routed(src, db, active.as_deref(), org, &mut seen).await;
        if let Err(code) = result {
            tracing::warn!(org = %org.login, code = code.as_str(), "repo list could not be read");
        } else {
            ok += 1;
        }
        state.finish(org.id, Instant::now(), result.err());
        emit(org);
    }
    ok
}

/// Every stored org with where its repo list stands.
pub fn list_repo_orgs_with(db: &Db, state: &CatalogState) -> Result<Vec<RepoOrg>, OrgsError> {
    Ok(db
        .list_orgs()
        .map_err(|e| OrgsError::from(&e))?
        .into_iter()
        .map(|o| {
            let (status, error) = state.status(o.id);
            RepoOrg {
                login: o.login,
                enabled: o.enabled,
                status,
                error,
            }
        })
        .collect())
}

/// The stored orgs, enabled or not, for the Repos view (database only).
#[tauri::command]
#[specta::specta]
pub fn list_repo_orgs(
    db: State<'_, Arc<Db>>,
    state: State<'_, Arc<CatalogState>>,
) -> Result<Vec<RepoOrg>, OrgsError> {
    list_repo_orgs_with(&db, &state)
}

/// Starts reading the repo lists that are due, or every enabled org's with
/// `force`, in the background; `repos://catalog` announces each org. Without
/// `force` it does nothing while background sync is off.
#[tauri::command]
#[specta::specta]
pub fn refresh_repo_catalog(
    app: tauri::AppHandle,
    db: State<'_, Arc<Db>>,
    state: State<'_, Arc<CatalogState>>,
    force: bool,
) {
    if !force && crate::platform::flag_on(std::env::var_os("OCTOLOCO_NO_SYNC")) {
        return;
    }
    let (db, state) = (Arc::clone(&db), Arc::clone(&state));
    tauri::async_runtime::spawn(async move {
        refresh_catalog(&SystemClients, &db, &state, force, &TauriSink(app)).await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gh::error::GhError;
    use serde_json::{Value, json};

    /// Serves `pages` in order; past the last one (or with none) it refuses.
    #[derive(Clone, Default)]
    struct Fake {
        pages: Vec<Value>,
        calls: Arc<Mutex<Vec<String>>>,
    }
    impl ClientSource for Fake {
        type Client = Fake;
        fn primary(&self) -> Fake {
            self.clone()
        }
        async fn for_account(&self, _login: &str) -> Result<Fake, GhError> {
            Ok(self.clone())
        }
    }
    /// Records `org:Status` per event.
    #[derive(Default)]
    struct Rec(Mutex<Vec<String>>);
    impl EventSink for Rec {
        fn emit<E: Event + Serialize + Clone>(&self, event: &E) {
            let v = serde_json::to_value(event).unwrap();
            self.0.lock().unwrap().push(format!(
                "{}:{}",
                v["org"].as_str().unwrap(),
                v["status"].as_str().unwrap()
            ));
        }
    }
    fn fake(pages: Vec<Value>) -> Fake {
        Fake {
            pages,
            calls: Arc::default(),
        }
    }
    async fn run(c: &Fake, db: &Db, st: &CatalogState, force: bool) -> usize {
        refresh_catalog(c, db, st, force, &Rec::default()).await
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
            self.pages
                .get(c.len() - 1)
                .cloned()
                .ok_or_else(|| GhError::Forbidden("no".into()))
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
        // GitHub's cursors are URL-safe base64: `-` and `_` turn up in them.
        let c = fake(vec![
            page(&["api", "web"], Some("Y3Vyc29yOnYyOpK-YXBp_w==")),
            page(&["zeta"], None),
        ]);
        let st = CatalogState::default();
        assert_eq!(run(&c, &db, &st, false).await, 1);
        assert_eq!(names(&db), ["acme/api", "acme/web", "acme/zeta"]);
        assert_eq!(
            c.calls.lock().unwrap().as_slice(),
            ["org=acme", "org=acme,after=Y3Vyc29yOnYyOpK-YXBp_w==", ""]
        );
        // A second refresh is idempotent.
        let c2 = fake(vec![page(&["api", "web", "zeta"], None)]);
        assert_eq!(run(&c2, &db, &st, true).await, 1);
        assert_eq!(names(&db).len(), 3);
        let _ = std::fs::remove_file(path);
    }

    #[tokio::test]
    async fn a_failing_org_stores_nothing_and_says_why() {
        let (db, path) = db_with_org();
        let st = CatalogState::default();
        let rec = Rec::default();
        assert_eq!(
            refresh_catalog(&fake(vec![]), &db, &st, false, &rec).await,
            0
        );
        assert!(names(&db).is_empty());
        assert_eq!(
            rec.0.lock().unwrap().as_slice(),
            ["acme:Loading", "acme:Failed"]
        );
        let orgs = list_repo_orgs_with(&db, &st).unwrap();
        assert_eq!(orgs[0].status, CatalogStatus::Failed);
        assert_eq!(orgs[0].error, Some(SyncErrorCode::Forbidden));
        let _ = std::fs::remove_file(path);
    }

    #[tokio::test]
    async fn an_org_enabled_later_is_read_at_once_and_a_loaded_one_is_not_read_again() {
        let (db, path) = db_with_org();
        let st = CatalogState::default();
        assert_eq!(
            run(&fake(vec![page(&["api"], None)]), &db, &st, false).await,
            1
        );
        db.write(|c| {
            c.execute(
                "INSERT INTO org (id, account_id, login, enabled) VALUES (2, 1, 'lumen', 1), (3, 1, 'off', 0)",
                [],
            )?;
            Ok(())
        })
        .unwrap();
        let c = fake(vec![page(&[], None)]);
        assert_eq!(run(&c, &db, &st, false).await, 1);
        assert_eq!(c.calls.lock().unwrap().as_slice(), ["org=lumen", ""]);
        let status: Vec<_> = list_repo_orgs_with(&db, &st)
            .unwrap()
            .into_iter()
            .map(|o| (o.login, o.enabled, o.status))
            .collect();
        assert_eq!(
            status,
            [
                ("acme".to_string(), true, CatalogStatus::Loaded),
                ("lumen".to_string(), true, CatalogStatus::Loaded),
                ("off".to_string(), false, CatalogStatus::NotLoaded),
            ]
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_failed_org_is_due_again_sooner_than_a_loaded_one_and_never_while_loading() {
        let st = CatalogState::default();
        let t = Instant::now();
        assert!(st.begin(1, t, false));
        assert!(!st.begin(1, t, true), "one read at a time");
        st.finish(1, t, Some(SyncErrorCode::Network));
        assert!(!st.begin(1, t, false));
        assert!(st.begin(1, t + RETRY_GAP, false));
        st.finish(1, t, None);
        assert!(!st.begin(1, t + RETRY_GAP, false));
        assert!(st.begin(1, t + MIN_GAP, false));
        st.finish(1, t, None);
        assert!(st.begin(1, t, true), "forced");
    }

    #[tokio::test]
    async fn contributed_marks_are_stored_and_survive_a_refused_query() {
        let (db, path) = db_with_org();
        let st = CatalogState::default();
        let mut repos = page(&["api", "web"], None);
        repos["data"]["repositoryOwner"]["repositories"]["nodes"][0]["pushedAt"] =
            json!("2026-12-01T10:00:00Z");
        let mine = json!({"data": {"viewer": {"repositoriesContributedTo": {
            "pageInfo": {"hasNextPage": false, "endCursor": null}, "nodes": [{"id": "R_api"}]}}}});
        run(&fake(vec![repos.clone(), mine]), &db, &st, true).await;
        let read = || {
            db.read(|c| {
                Ok(c.query_row(
                    "SELECT group_concat(name || ':' || contributed || ':' || COALESCE(pushed_at, '-'))
                       FROM (SELECT * FROM repo ORDER BY name)",
                    [],
                    |r| r.get::<_, String>(0),
                )?)
            })
            .unwrap()
        };
        assert_eq!(read(), "api:1:2026-12-01T10:00:00Z,web:0:-");
        assert_eq!(run(&fake(vec![repos]), &db, &st, true).await, 1);
        assert_eq!(read(), "api:1:2026-12-01T10:00:00Z,web:0:-");
        drop(db);
        let _ = std::fs::remove_file(path);
    }
}
