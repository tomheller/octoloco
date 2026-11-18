//! S5 (#36): `list_orgs`, `refresh_orgs` and `set_org_enabled`. Every gh
//! call goes through a counting fake, so a test fails if `list_orgs`
//! touches gh, if `refresh_orgs` skips the viewer read or stores on error,
//! or if an error leaks raw text.

use super::*;
use rusqlite::OptionalExtension;
use serde_json::json;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

const SECRET: &str = "ghp_SECRET_TOKEN_stderr";

/// A fresh file-backed Db (the read pool needs a file) unique to `tag`.
fn file_db(tag: &str) -> (Db, PathBuf) {
    let dir = std::env::temp_dir().join(format!("octoloco-a36-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    (Db::open(&dir.join("t.db")).unwrap(), dir)
}

fn org_page(logins: &[&str]) -> Value {
    Value::Array(
        logins
            .iter()
            .map(|l| json!({ "login": l, "id": 1, "description": "x" }))
            .collect(),
    )
}

/// A scripted gh client that counts every call it receives.
struct CountingGh {
    viewer: Mutex<Result<Value, GhError>>,
    orgs: Mutex<Result<Value, GhError>>,
    viewer_calls: AtomicUsize,
    org_calls: AtomicUsize,
    other_calls: AtomicUsize,
}

impl CountingGh {
    fn new(viewer: Result<Value, GhError>, orgs: Result<Value, GhError>) -> Self {
        Self {
            viewer: Mutex::new(viewer),
            orgs: Mutex::new(orgs),
            viewer_calls: AtomicUsize::new(0),
            org_calls: AtomicUsize::new(0),
            other_calls: AtomicUsize::new(0),
        }
    }
    fn ok(me: &str, logins: &[&str]) -> Self {
        Self::new(Ok(json!({ "login": me })), Ok(org_page(logins)))
    }
    fn total(&self) -> usize {
        self.viewer_calls.load(Ordering::SeqCst)
            + self.org_calls.load(Ordering::SeqCst)
            + self.other_calls.load(Ordering::SeqCst)
    }
    fn other(&self) -> GhError {
        self.other_calls.fetch_add(1, Ordering::SeqCst);
        GhError::Forbidden("unexpected gh call".into())
    }
}

impl GhClient for CountingGh {
    async fn auth_status(&self) -> Result<String, GhError> {
        Err(self.other())
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        self.viewer_calls.fetch_add(1, Ordering::SeqCst);
        self.viewer.lock().unwrap().clone()
    }
    async fn graphql(&self, _q: &str, _v: &[(&str, &str)]) -> Result<Value, GhError> {
        Err(self.other())
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        Err(self.other())
    }
    async fn my_teams(&self, _page: u32) -> Result<Value, GhError> {
        Err(self.other())
    }
}

impl OrgsClient for CountingGh {
    async fn viewer_orgs_page(&self, _page: u32) -> Result<Value, GhError> {
        self.org_calls.fetch_add(1, Ordering::SeqCst);
        self.orgs.lock().unwrap().clone()
    }
}

fn stored(db: &Db) -> Vec<(String, bool)> {
    db.list_orgs()
        .unwrap()
        .into_iter()
        .map(|r| (r.login, r.enabled))
        .collect()
}

fn account_login(db: &Db) -> Option<String> {
    db.read(|c| {
        Ok(
            c.query_row("SELECT login FROM account ORDER BY id LIMIT 1", [], |r| {
                r.get(0)
            })
            .optional()?,
        )
    })
    .unwrap()
}

fn org_count(db: &Db) -> i64 {
    db.read(|c| Ok(c.query_row("SELECT count(*) FROM org", [], |r| r.get(0))?))
        .unwrap()
}

// --- S5 clause 1 (#36): list_orgs answers from the database with no gh call ---

#[tokio::test]
async fn list_orgs_reads_the_database_and_never_calls_gh() {
    let (db, dir) = file_db("list");
    let seed = CountingGh::ok("octo", &["acme", "beta"]);
    refresh_orgs_with(&db, &seed).await.unwrap();
    db.set_org_enabled("beta", true).unwrap();

    // A client whose every call fails: list must not touch it.
    let gh = CountingGh::new(
        Err(GhError::Network(SECRET.into())),
        Err(GhError::Network(SECRET.into())),
    );
    let got = list_orgs_with(&db, &gh).unwrap();
    assert_eq!(
        got,
        vec![
            Org {
                login: "acme".into(),
                enabled: false
            },
            Org {
                login: "beta".into(),
                enabled: true
            },
        ]
    );
    assert_eq!(gh.total(), 0, "list_orgs called gh");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn list_orgs_on_a_fresh_database_is_empty_without_gh() {
    let (db, dir) = file_db("list-empty");
    let gh = CountingGh::ok("octo", &["acme"]);
    assert_eq!(list_orgs_with(&db, &gh), Ok(vec![]));
    assert_eq!(gh.total(), 0, "list_orgs called gh");
    let _ = std::fs::remove_dir_all(dir);
}

// --- S5 clause 2 (#36): refresh_orgs fetches through gh, stores, codes only ---

#[tokio::test]
async fn refresh_stores_new_orgs_disabled_for_the_gh_viewer() {
    let (db, dir) = file_db("refresh");
    let gh = CountingGh::ok("Octo", &["acme", "Beta"]);
    let got = refresh_orgs_with(&db, &gh).await.unwrap();
    assert_eq!(
        got.iter()
            .map(|o| (o.login.as_str(), o.enabled))
            .collect::<Vec<_>>(),
        vec![("acme", false), ("beta", false)]
    );
    assert_eq!(
        stored(&db),
        vec![("acme".into(), false), ("beta".into(), false)]
    );
    // `me` is the authenticated gh user, read once; orgs read once (short
    // page); nothing else (no auth_status, graphql, rate_limit, teams).
    assert_eq!(account_login(&db).as_deref(), Some("octo"));
    assert_eq!(gh.viewer_calls.load(Ordering::SeqCst), 1);
    assert_eq!(gh.org_calls.load(Ordering::SeqCst), 1);
    assert_eq!(gh.other_calls.load(Ordering::SeqCst), 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn rerun_keeps_an_enabled_flag_and_adds_new_orgs_disabled() {
    let (db, dir) = file_db("rerun");
    refresh_orgs_with(&db, &CountingGh::ok("octo", &["acme", "beta"]))
        .await
        .unwrap();
    set_org_enabled_with(&db, "acme", true).unwrap();
    let got = refresh_orgs_with(&db, &CountingGh::ok("octo", &["ACME", "beta", "gamma"]))
        .await
        .unwrap();
    assert_eq!(
        got.iter()
            .map(|o| (o.login.as_str(), o.enabled))
            .collect::<Vec<_>>(),
        vec![("acme", true), ("beta", false), ("gamma", false)]
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn gh_failures_map_to_codes_and_store_nothing() {
    let cases = [
        (GhError::GhMissing, OrgsError::GhMissing),
        (GhError::NotAuthenticated, OrgsError::NotAuthenticated),
        (GhError::RateLimited { reset: 7 }, OrgsError::RateLimited),
        (GhError::Network(SECRET.into()), OrgsError::Network),
        (GhError::Parse(SECRET.into()), OrgsError::Parse),
        (GhError::GraphQl(vec![SECRET.into()]), OrgsError::GraphQl),
        (GhError::Forbidden(SECRET.into()), OrgsError::Forbidden),
    ];
    for (i, (err, want)) in cases.into_iter().enumerate() {
        // Failing at the viewer read: no org read, nothing stored.
        let (db, dir) = file_db(&format!("fail-viewer-{i}"));
        let gh = CountingGh::new(Err(err.clone()), Ok(org_page(&["acme"])));
        assert_eq!(refresh_orgs_with(&db, &gh).await, Err(want), "{err:?}");
        assert_eq!(gh.org_calls.load(Ordering::SeqCst), 0);
        assert_eq!(org_count(&db), 0);
        assert_eq!(account_login(&db), None);
        let _ = std::fs::remove_dir_all(dir);

        // Failing at the orgs read: nothing stored, not even the account.
        let (db, dir) = file_db(&format!("fail-orgs-{i}"));
        let gh = CountingGh::new(Ok(json!({ "login": "octo" })), Err(err.clone()));
        assert_eq!(refresh_orgs_with(&db, &gh).await, Err(want), "{err:?}");
        assert_eq!(org_count(&db), 0);
        assert_eq!(account_login(&db), None);
        let _ = std::fs::remove_dir_all(dir);

        // The code serializes as its bare name: no raw text, no reset.
        let json = serde_json::to_string(&want).unwrap();
        assert_eq!(json, format!("\"{want:?}\""));
        assert!(!json.contains("SECRET") && !json.contains('7'), "{json}");
    }
}

#[tokio::test]
async fn unparseable_viewer_or_org_page_is_a_parse_code() {
    for (viewer, orgs) in [
        (json!({ "nologin": SECRET }), org_page(&["acme"])),
        (json!({ "login": "  " }), org_page(&["acme"])),
        (json!({ "login": "octo" }), json!({ "message": SECRET })),
        (json!({ "login": "octo" }), json!([{ "id": 1 }])),
    ] {
        let (db, dir) = file_db("parse");
        let gh = CountingGh::new(Ok(viewer), Ok(orgs));
        assert_eq!(refresh_orgs_with(&db, &gh).await, Err(OrgsError::Parse));
        assert_eq!(org_count(&db), 0);
        assert_eq!(account_login(&db), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[tokio::test]
async fn hostile_org_logins_refuse_the_whole_batch() {
    for bad in [
        "acme; DROP TABLE org",
        "../etc",
        "-leading",
        "a\u{0}b",
        "<script>",
        SECRET,
    ] {
        let (db, dir) = file_db("hostile");
        let gh = CountingGh::ok("octo", &["good-org", bad, "other"]);
        let got = refresh_orgs_with(&db, &gh).await;
        assert!(
            matches!(got, Err(OrgsError::Parse | OrgsError::InvalidLogin)),
            "{bad:?} -> {got:?}"
        );
        assert_eq!(org_count(&db), 0, "{bad:?} stored a partial batch");
        assert_eq!(account_login(&db), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[tokio::test]
async fn hostile_viewer_login_is_refused_and_stores_nothing() {
    let (db, dir) = file_db("hostile-me");
    let gh = CountingGh::ok("octo; DROP TABLE account", &["acme"]);
    assert_eq!(
        refresh_orgs_with(&db, &gh).await,
        Err(OrgsError::InvalidLogin)
    );
    assert_eq!(org_count(&db), 0);
    assert_eq!(account_login(&db), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn db_errors_map_to_codes_without_raw_text() {
    let cases = [
        (
            DbError::InvalidOrgLogin(SECRET.into()),
            OrgsError::InvalidLogin,
        ),
        (DbError::MissingMe, OrgsError::InvalidLogin),
        (DbError::UnknownOrg(SECRET.into()), OrgsError::UnknownOrg),
        (
            DbError::AmbiguousOrg(SECRET.into()),
            OrgsError::AmbiguousOrg,
        ),
        (
            DbError::InvalidSyncErrorCode(SECRET.into()),
            OrgsError::Database,
        ),
        (DbError::Poisoned, OrgsError::Database),
    ];
    for (err, want) in cases {
        let got = OrgsError::from(&err);
        assert_eq!(got, want, "{err:?}");
        let json = serde_json::to_string(&got).unwrap();
        assert!(!json.contains("SECRET"), "leak in {json}");
    }
}

#[tokio::test]
async fn set_org_enabled_round_trips_and_refuses_an_unknown_org() {
    let (db, dir) = file_db("toggle");
    refresh_orgs_with(&db, &CountingGh::ok("octo", &["acme", "beta"]))
        .await
        .unwrap();
    assert_eq!(set_org_enabled_with(&db, "Acme", true), Ok(()));
    assert_eq!(
        stored(&db),
        vec![("acme".into(), true), ("beta".into(), false)]
    );
    assert_eq!(set_org_enabled_with(&db, "acme", false), Ok(()));
    assert_eq!(
        stored(&db),
        vec![("acme".into(), false), ("beta".into(), false)]
    );
    assert_eq!(
        set_org_enabled_with(&db, "nobody", true),
        Err(OrgsError::UnknownOrg)
    );
    assert_eq!(
        stored(&db),
        vec![("acme".into(), false), ("beta".into(), false)]
    );
    let _ = std::fs::remove_dir_all(dir);
}

// --- S5 clause 3 (#36): the commands are registered and bindings.ts is regenerated ---

#[test]
fn org_commands_are_registered_and_in_the_committed_bindings() {
    let path = std::env::temp_dir().join(format!(
        "octoloco-a36-orgs-registered-{}.ts",
        std::process::id()
    ));
    crate::ipc_builder()
        .export(specta_typescript::Typescript::default(), &path)
        .expect("export");
    let fresh = std::fs::read_to_string(&path).expect("read");
    let _ = std::fs::remove_file(&path);
    let committed = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(crate::BINDINGS_PATH),
    )
    .expect("read committed bindings");
    for ts in [&fresh, &committed] {
        for name in [
            "listOrgs",
            "refreshOrgs",
            "setOrgEnabled",
            "OrgsError",
            "export type Org =",
        ] {
            assert!(ts.contains(name), "{name} missing from bindings");
        }
    }
}
