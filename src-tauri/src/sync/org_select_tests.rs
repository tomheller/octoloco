//! S5/S6/S7 discovery loop: enabled orgs only, every page followed, and one
//! org's gh error leaves the other orgs' data stored.

use super::discovery::*;
use crate::db::Db;
use crate::gh::client::GhClient;
use crate::gh::discovery::SEARCH_QUERY;
use crate::gh::error::GhError;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Mutex;

const CURSOR_2: &str = "Y3Vyc29yOjI=";

/// A recorded fixture page with `example-org` renamed to `org`, and its
/// node ids tagged with `org` so each org's PRs and repos stay distinct.
fn fixture(name: &str, org: &str) -> Value {
    let s = std::fs::read_to_string(format!("tests/fixtures/{name}")).unwrap();
    let s = s
        .replace("example-org", org)
        .replace("\"id\":\"PR_kwDO", &format!("\"id\":\"PR_kwDO{org}"))
        .replace("\"id\":\"R_kgDO", &format!("\"id\":\"R_kgDO{org}"));
    serde_json::from_str(&s).unwrap()
}

/// The recorded author page is empty, so serve page 2 of involves with its
/// PR renumbered to #40: a PR only `author:@me` finds.
fn author_page(org: &str) -> Value {
    let mut v = fixture("search_involves_2.json", org);
    let node = &mut v["data"]["search"]["nodes"][0];
    node["number"] = 40.into();
    node["id"] = format!("PR_kwDO{org}AuTh40").into();
    node["url"] = format!("https://github.com/{org}/widgets/pull/40").into();
    v
}

type Call = Vec<(String, String)>;

/// Fixture `GhClient`: serves pages keyed by (search string, cursor), or a
/// scripted error, and records every graphql call. Any other call fails.
struct Fixture {
    pages: Vec<(String, Option<String>, Result<Value, GhError>)>,
    calls: Mutex<Vec<Call>>,
}

impl Fixture {
    fn new() -> Self {
        Fixture {
            pages: Vec::new(),
            calls: Mutex::new(Vec::new()),
        }
    }

    fn page(mut self, q: String, after: Option<&str>, v: Result<Value, GhError>) -> Self {
        self.pages.push((q, after.map(String::from), v));
        self
    }

    /// All three searches for `org`, involves split over two pages.
    fn org(self, org: &str) -> Self {
        self.page(
            format!("is:pr is:open org:{org} involves:@me"),
            None,
            Ok(fixture("search_involves_1.json", org)),
        )
        .page(
            format!("is:pr is:open org:{org} involves:@me"),
            Some(CURSOR_2),
            Ok(fixture("search_involves_2.json", org)),
        )
        .page(
            format!("is:pr is:open org:{org} review-requested:@me"),
            None,
            Ok(fixture("search_review_requested.json", org)),
        )
        .page(
            format!("is:pr is:open org:{org} author:@me"),
            None,
            Ok(author_page(org)),
        )
    }

    /// Like `org`, but the review-requested search fails with a gh error.
    fn failing_org(self, org: &str) -> Self {
        let mut f = self.org(org);
        let q = format!("is:pr is:open org:{org} review-requested:@me");
        for p in &mut f.pages {
            if p.0 == q {
                p.2 = Err(GhError::Network("connection reset".into()));
            }
        }
        f
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }

    fn queries(&self) -> Vec<String> {
        self.calls()
            .into_iter()
            .map(|c| c.iter().find(|(k, _)| k == "q").unwrap().1.clone())
            .collect()
    }
}

impl GhClient for Fixture {
    async fn auth_status(&self) -> Result<String, GhError> {
        Err(GhError::Forbidden("not used by discovery".into()))
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        Err(GhError::Forbidden("not used by discovery".into()))
    }
    async fn graphql(&self, query: &str, vars: &[(&str, &str)]) -> Result<Value, GhError> {
        assert_eq!(
            query, SEARCH_QUERY,
            "discovery sends only the search template"
        );
        let vars: Call = vars
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        self.calls.lock().unwrap().push(vars.clone());
        let get = |k: &str| vars.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        let (q, after) = (get("q"), get("after"));
        self.pages
            .iter()
            .find(|(pq, pa, _)| Some(pq) == q.as_ref() && *pa == after)
            .map(|(_, _, v)| v.clone())
            .unwrap_or_else(|| {
                Err(GhError::Parse(format!(
                    "no fixture page for {q:?} {after:?}"
                )))
            })
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        Err(GhError::Forbidden("not used by discovery".into()))
    }
    async fn my_teams(&self, _page: u32) -> Result<Value, GhError> {
        Err(GhError::Forbidden("not used by discovery".into()))
    }
}

/// A temp-file DB, removed on drop.
struct TempDb {
    db: Db,
    dir: PathBuf,
}

impl Drop for TempDb {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Opens a fresh DB with account `me` and the given `(id, login, enabled)` orgs.
fn temp_db(tag: &str, orgs: &[(i64, &str, bool)]) -> TempDb {
    let dir = std::env::temp_dir().join(format!("octoloco-sync-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("t.db")).unwrap();
    db.write(|c| {
        c.execute("INSERT INTO account (id, login) VALUES (1, 'me')", [])?;
        for (id, login, enabled) in orgs {
            c.execute(
                "INSERT INTO org (id, account_id, login, enabled) VALUES (?1, 1, ?2, ?3)",
                rusqlite::params![id, login, enabled],
            )?;
        }
        Ok(())
    })
    .unwrap();
    TempDb { db, dir }
}

/// Stored PR numbers per org login, as `owner/repo#n`, sorted.
fn stored_prs(db: &Db, org_login: &str) -> Vec<String> {
    db.read(|c| {
        let mut s = c.prepare(
            "SELECT r.full_name || '#' || p.number FROM pull_request p
             JOIN repo r ON r.id = p.repo_id JOIN org o ON o.id = r.org_id
             WHERE o.login = ?1 ORDER BY 1",
        )?;
        let rows = s.query_map([org_login], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
    .unwrap()
}

fn count(db: &Db, sql: &str) -> i64 {
    db.read(|c| Ok(c.query_row(sql, [], |r| r.get(0))?))
        .unwrap()
}

fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(f)
}

/// Every PR the fixture pages hold for one org, sorted.
fn all_prs(org: &str) -> Vec<String> {
    ["docs#7", "widgets#12", "widgets#3", "widgets#40"]
        .iter()
        .map(|s| format!("{org}/{s}"))
        .collect()
}

// --- S5 clause 1: runs the three queries for each enabled org only, skipping disabled ones ---

#[test]
fn enabled_orgs_reads_only_enabled_rows() {
    let t = temp_db(
        "en",
        &[(1, "acme", true), (2, "beta", false), (3, "gamma", true)],
    );
    let logins: Vec<String> = enabled_orgs(&t.db)
        .unwrap()
        .into_iter()
        .map(|o| o.login)
        .collect();
    assert_eq!(logins, ["acme", "gamma"]);
}

#[test]
fn disabled_org_is_never_queried_or_stored() {
    let t = temp_db("dis", &[(1, "acme", true), (2, "beta", false)]);
    // beta has pages available: only `enabled` keeps it from being synced.
    let gh = Fixture::new().org("acme").org("beta");
    let out = block_on(discover_enabled(&gh, &t.db)).unwrap();

    assert_eq!(out.len(), 1);
    assert_eq!(out[0].org.login, "acme");
    assert!(out[0].result.is_ok(), "{:?}", out[0].result);

    let qs = gh.queries();
    assert!(qs.iter().all(|q| !q.contains("org:beta")), "{qs:?}");
    assert!(stored_prs(&t.db, "beta").is_empty());
    assert_eq!(
        count(&t.db, "SELECT COUNT(*) FROM repo WHERE org_id = 2"),
        0
    );
    assert_eq!(stored_prs(&t.db, "acme"), all_prs("acme"));
}

#[test]
fn each_enabled_org_runs_exactly_the_three_searches() {
    let t = temp_db("three", &[(1, "acme", true), (2, "gamma", true)]);
    let gh = Fixture::new().org("acme").org("gamma");
    block_on(discover_enabled(&gh, &t.db)).unwrap();

    let mut qs = gh.queries();
    qs.dedup();
    assert_eq!(
        qs,
        [
            "is:pr is:open org:acme involves:@me",
            "is:pr is:open org:acme review-requested:@me",
            "is:pr is:open org:acme author:@me",
            "is:pr is:open org:gamma involves:@me",
            "is:pr is:open org:gamma review-requested:@me",
            "is:pr is:open org:gamma author:@me",
        ]
    );
}

#[test]
fn author_only_pr_is_stored() {
    let t = temp_db("auth", &[(1, "acme", true)]);
    block_on(discover_enabled(&Fixture::new().org("acme"), &t.db)).unwrap();
    assert!(stored_prs(&t.db, "acme").contains(&"acme/widgets#40".to_string()));
}

fn stored_ids(db: &Db, sql: &str) -> Vec<String> {
    db.read(|c| {
        let mut s = c.prepare(sql)?;
        let rows = s.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
    .unwrap()
}

#[test]
fn stored_keys_are_the_supplied_node_ids() {
    let t = temp_db("ids", &[(1, "acme", true)]);
    block_on(discover_enabled(&Fixture::new().org("acme"), &t.db)).unwrap();
    // Exactly the ids gh sent (fixture ids, tagged per org), nothing derived.
    assert_eq!(
        stored_ids(&t.db, "SELECT node_id FROM pull_request ORDER BY 1"),
        [
            "PR_kwDOacmeAuTh40",
            "PR_kwDOacmeJx2mQs6E0qWm",
            "PR_kwDOacmeJx2mQs6Fh3Ka",
            "PR_kwDOacmeKc9pLw6Ab1Tz",
        ]
    );
    assert_eq!(
        stored_ids(&t.db, "SELECT node_id FROM repo ORDER BY 1"),
        ["R_kgDOacmeJx2mQs", "R_kgDOacmeKc9pLw"]
    );
}

#[test]
fn prs_without_node_ids_fail_the_org_and_write_nothing() {
    let t = temp_db("noids", &[(1, "acme", true)]);
    // Page 2 of involves carries a PR with a blank node id.
    let mut gh = Fixture::new().org("acme");
    for p in &mut gh.pages {
        if p.1.as_deref() == Some(CURSOR_2) {
            let v = p.2.as_mut().unwrap();
            v["data"]["search"]["nodes"][0]["id"] = "".into();
        }
    }
    let out = block_on(discover_enabled(&gh, &t.db)).unwrap();
    assert!(out[0].result.is_err(), "{:?}", out[0].result);
    assert_eq!(count(&t.db, "SELECT COUNT(*) FROM pull_request"), 0);
    assert_eq!(count(&t.db, "SELECT COUNT(*) FROM repo"), 0);
}

// --- S6 clause 2: follows pagination until the last page against the fixture client ---

#[test]
fn involves_search_is_followed_to_its_last_page() {
    let t = temp_db("page", &[(1, "acme", true)]);
    let gh = Fixture::new().org("acme");
    let out = block_on(discover_enabled(&gh, &t.db)).unwrap();
    assert!(out[0].result.is_ok(), "{:?}", out[0].result);

    // Page 2 was requested with page 1's cursor, and nothing after it.
    let involves: Vec<Call> = gh
        .calls()
        .into_iter()
        .filter(|c| c.iter().any(|(_, v)| v.ends_with("involves:@me")))
        .collect();
    assert_eq!(involves.len(), 2, "{involves:?}");
    assert!(!involves[0].iter().any(|(k, _)| k == "after"));
    assert!(involves[1].contains(&("after".into(), CURSOR_2.into())));

    // widgets#3 exists only on page 2 of involves:@me.
    let prs = stored_prs(&t.db, "acme");
    assert!(prs.contains(&"acme/widgets#3".to_string()), "{prs:?}");
    assert!(prs.contains(&"acme/widgets#12".to_string()), "{prs:?}");
}

#[test]
fn page_two_participants_and_labels_are_stored() {
    let t = temp_db("page2", &[(1, "acme", true)]);
    block_on(discover_enabled(&Fixture::new().org("acme"), &t.db)).unwrap();
    let labels = count(
        &t.db,
        "SELECT COUNT(*) FROM pr_label pl JOIN label l ON l.id = pl.label_id
         JOIN pull_request p ON p.node_id = pl.pr_id
         WHERE p.number = 3 AND l.name = 'dependencies'",
    );
    assert_eq!(labels, 1);
    let teams = count(
        &t.db,
        "SELECT COUNT(*) FROM pr_participant pp JOIN pull_request p ON p.node_id = pp.pr_id
         WHERE p.number = 12 AND pp.is_team = 1 AND pp.login = 'acme/core'",
    );
    assert_eq!(teams, 1);
}

// --- S7 clause 3: a gh error on one org leaves the other orgs' data stored ---

#[test]
fn gh_error_on_one_org_keeps_the_other_orgs_data() {
    let t = temp_db(
        "err",
        &[(1, "acme", true), (2, "beta", true), (3, "gamma", true)],
    );
    // beta fails mid-way, between two good orgs.
    let gh = Fixture::new().org("acme").failing_org("beta").org("gamma");
    let out = block_on(discover_enabled(&gh, &t.db)).unwrap();

    let by: Vec<(&str, bool)> = out
        .iter()
        .map(|o| (o.org.login.as_str(), o.result.is_ok()))
        .collect();
    assert_eq!(by, [("acme", true), ("beta", false), ("gamma", true)]);
    assert!(matches!(
        out[1].result,
        Err(OrgSyncError::Gh(GhError::Network(_)))
    ));

    assert_eq!(stored_prs(&t.db, "acme"), all_prs("acme"));
    assert_eq!(stored_prs(&t.db, "gamma"), all_prs("gamma"));
    // beta's partial results (involves succeeded) were not written.
    assert!(stored_prs(&t.db, "beta").is_empty());
}

#[test]
fn gh_error_keeps_the_failing_orgs_previous_data() {
    let t = temp_db("prev", &[(1, "acme", true), (2, "beta", true)]);
    block_on(discover_enabled(
        &Fixture::new().org("acme").org("beta"),
        &t.db,
    ))
    .unwrap();
    let before = stored_prs(&t.db, "beta");
    assert!(!before.is_empty());

    let gh = Fixture::new().org("acme").failing_org("beta");
    let out = block_on(discover_enabled(&gh, &t.db)).unwrap();
    assert!(out[1].result.is_err());
    assert_eq!(stored_prs(&t.db, "beta"), before);
    assert_eq!(stored_prs(&t.db, "acme"), all_prs("acme"));
}

// --- S5 clause 3 (#32): EnabledOrg cannot be built outside the sync module with a disabled org or a mismatched id ---
// Outside the sync module the only ways to get an EnabledOrg are
// `enabled_orgs` and `EnabledOrg::lookup` (a struct literal does not
// compile: see the compile_fail doctest on `EnabledOrg`).

#[test]
fn clause3_lookup_refuses_a_disabled_org() {
    let t = temp_db("seal-off", &[(1, "acme", true), (2, "beta", false)]);
    assert_eq!(EnabledOrg::lookup(&t.db, 2, "beta").unwrap(), None);
    let acme = EnabledOrg::lookup(&t.db, 1, "acme").unwrap().unwrap();
    assert_eq!((acme.id, acme.login.as_str()), (1, "acme"));
}

#[test]
fn clause3_lookup_refuses_an_id_that_does_not_match_its_login() {
    let t = temp_db("seal-id", &[(1, "acme", true), (2, "beta", true)]);
    assert_eq!(EnabledOrg::lookup(&t.db, 2, "acme").unwrap(), None);
    assert_eq!(EnabledOrg::lookup(&t.db, 1, "beta").unwrap(), None);
    assert_eq!(EnabledOrg::lookup(&t.db, 9, "acme").unwrap(), None);
    assert_eq!(
        EnabledOrg::lookup(&t.db, 2, "beta").unwrap(),
        enabled_orgs(&t.db).unwrap().pop()
    );
}
