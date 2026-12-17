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
                enabled: false,
                personal: false
            },
            Org {
                login: "beta".into(),
                enabled: true,
                personal: false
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
async fn the_own_namespace_is_flagged_and_listed_first() {
    let (db, dir) = file_db("own-first");
    let got = refresh_account_with(&db, &CountingGh::ok("Zed", &["acme", "beta"]))
        .await
        .unwrap();
    assert_eq!(
        got.iter()
            .map(|o| (o.login.as_str(), o.personal))
            .collect::<Vec<_>>(),
        [("zed", true), ("acme", false), ("beta", false)]
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn account_refresh_offers_the_viewers_own_namespace_disabled() {
    let (db, dir) = file_db("own-space");
    let got = refresh_account_with(&db, &CountingGh::ok("Octo", &["acme"]))
        .await
        .unwrap();
    assert_eq!(
        got.iter()
            .map(|o| (o.login.as_str(), o.enabled))
            .collect::<Vec<_>>(),
        [("octo", false), ("acme", false)]
    );
    // Again, and with the viewer already listed as an org: still one row each.
    let again = refresh_account_with(&db, &CountingGh::ok("octo", &["acme", "OCTO"]))
        .await
        .unwrap();
    assert_eq!(again.len(), 2);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn account_refresh_leaves_out_a_managed_user_login() {
    let (db, dir) = file_db("emu-space");
    let got = refresh_account_with(&db, &CountingGh::ok("octo_corp", &["acme"]))
        .await
        .unwrap();
    assert_eq!(
        got.iter().map(|o| o.login.as_str()).collect::<Vec<_>>(),
        ["acme"]
    );
    let _ = std::fs::remove_dir_all(dir);
}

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

// --- S5 (#52): the commands as shipped (RealGhClient, the real runner) against a logging fake gh first on PATH ---

/// Env vars set only for the child process: the fake gh dir and which
/// operation the child runs under it.
const FAKE_DIR_VAR: &str = "OCTOLOCO_A52_FAKE_GH_DIR";
const OP_VAR: &str = "OCTOLOCO_A52_OP";
const CHILD: &str = "commands::orgs::orgs_tests::s5_52_child_runs_an_op_under_a_fake_gh";

/// The file the fake gh prints for `gh api --hostname github.com <endpoint>`
/// (the endpoint is `$4`): every byte outside `[A-Za-z0-9]` becomes `_`,
/// matching the script's `tr`.
fn reply_file(endpoint: &str) -> String {
    let key: String = endpoint
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("r_{key}")
}

/// Runs `op` in a child copy of this test binary whose PATH starts with a
/// fake `gh` that logs every argv (one line per call) and prints the reply
/// file for its endpoint (`[]` if none). The child gets a fake token and a
/// dead proxy, so nothing could reach GitHub. Returns every logged call.
fn gh_calls_while(op: &str, replies: &[(&str, String)]) -> Vec<String> {
    let dir =
        std::env::temp_dir().join(format!("octoloco-a52-fake-gh-{op}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (endpoint, body) in replies {
        std::fs::write(dir.join(reply_file(endpoint)), body).unwrap();
    }
    let log = dir.join("calls.log");
    let script = format!(
        "#!/bin/sh\nprintf 'gh' >> '{l}'\nfor a in \"$@\"; do printf ' %s' \"$a\" >> '{l}'; done\n\
         printf '\\n' >> '{l}'\n\
         key=$(printf '%s' \"$4\" | tr -c 'A-Za-z0-9' '_')\n\
         if [ -f '{d}/r_'\"$key\" ]; then cat '{d}/r_'\"$key\"; else echo '[]'; fi\n",
        l = log.display(),
        d = dir.display()
    );
    let gh = dir.join("gh");
    std::fs::write(&gh, script).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();

    let proxy = "http://127.0.0.1:9";
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            CHILD,
            "--exact",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env_clear()
        .env("PATH", format!("{}:/usr/bin:/bin", dir.display()))
        .env("HOME", &dir)
        .env("GH_CONFIG_DIR", dir.join("gh-config"))
        .env("GH_TOKEN", "gho_fake_token_for_a52")
        .env("GITHUB_TOKEN", "gho_fake_token_for_a52")
        .env("HTTPS_PROXY", proxy)
        .env("HTTP_PROXY", proxy)
        .env("ALL_PROXY", proxy)
        .env(FAKE_DIR_VAR, &dir)
        .env(OP_VAR, op)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let calls: Vec<String> = std::fs::read_to_string(&log)
        .unwrap_or_default()
        .lines()
        .map(String::from)
        .collect();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "child {op} failed or did not run: {stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    calls
}

fn logins_json(logins: &[String]) -> String {
    serde_json::to_string(&org_page(
        &logins.iter().map(String::as_str).collect::<Vec<_>>(),
    ))
    .unwrap()
}

// --- S5 clause 1 (#52): list_orgs and set_org_enabled with a fake gh on PATH that logs every call show it was never invoked ---

#[test]
fn s5_52_c1_list_orgs_and_set_org_enabled_never_start_a_fake_gh_on_path() {
    let calls = gh_calls_while("list_and_set", &[]);
    assert!(
        calls.is_empty(),
        "list_orgs or set_org_enabled started gh: {calls:?}"
    );
}

// --- S5 clause 2 (#52): the test fails when list_orgs is changed to start gh through the real runner ---

/// `list_orgs_with` plus one call through the real runner (directly, or
/// through the RealGhClient it is handed): the fake on PATH logs it, so a
/// list_orgs changed either way fails the clause 1 test above.
#[test]
fn s5_52_c2_the_fake_gh_catches_list_orgs_starting_gh_through_the_real_runner() {
    for op in ["list_then_runner", "list_then_client"] {
        let calls = gh_calls_while(op, &[("user", r#"{"login":"octo"}"#.into())]);
        assert_eq!(
            calls,
            ["gh api --hostname github.com user"],
            "{op} reached gh but the fake did not log it"
        );
    }
}

// --- S5 clause 3 (#52): refresh_orgs makes exactly the viewer read and the user/orgs page reads, shown by the same fake gh log ---

#[test]
fn s5_52_c3_refresh_orgs_makes_the_viewer_read_then_one_org_page() {
    let calls = gh_calls_while(
        "refresh_one_page",
        &[
            ("user", r#"{"login":"octo"}"#.into()),
            (
                "user/orgs?per_page=100&page=1",
                logins_json(&["acme".into(), "beta".into()]),
            ),
        ],
    );
    assert_eq!(
        calls,
        [
            "gh api --hostname github.com user",
            "gh api --hostname github.com user/orgs?per_page=100&page=1",
        ]
    );
}

#[test]
fn s5_52_c3_refresh_orgs_follows_a_full_page_to_the_next_and_stops() {
    let full: Vec<String> = (0..100).map(|i| format!("org{i:03}")).collect();
    let calls = gh_calls_while(
        "refresh_two_pages",
        &[
            ("user", r#"{"login":"octo"}"#.into()),
            ("user/orgs?per_page=100&page=1", logins_json(&full)),
            (
                "user/orgs?per_page=100&page=2",
                logins_json(&["zeta".into()]),
            ),
        ],
    );
    assert_eq!(
        calls,
        [
            "gh api --hostname github.com user",
            "gh api --hostname github.com user/orgs?per_page=100&page=1",
            "gh api --hostname github.com user/orgs?per_page=100&page=2",
        ]
    );
}

/// Runs only as the child of the s5_52 tests (it needs the fake gh env).
/// Every op uses the commands' bodies as shipped, with `RealGhClient`.
#[test]
#[ignore = "child process of the s5_52 fake-gh tests"]
fn s5_52_child_runs_an_op_under_a_fake_gh() {
    let (Some(_), Some(op)) = (std::env::var_os(FAKE_DIR_VAR), std::env::var_os(OP_VAR)) else {
        return;
    };
    let (db, dir) = file_db("a52-child");
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let seed = |db: &Db| db.upsert_viewer_orgs("octo", &["acme", "beta"]).unwrap();
    match op.to_str().unwrap() {
        "list_and_set" => {
            assert_eq!(list_orgs_with(&db, &RealGhClient), Ok(vec![]));
            seed(&db);
            assert_eq!(list_orgs_with(&db, &RealGhClient).unwrap().len(), 2);
            set_org_enabled_with(&db, "beta", true).unwrap();
            assert_eq!(
                set_org_enabled_with(&db, "nobody", true),
                Err(OrgsError::UnknownOrg)
            );
            let got = list_orgs_with(&db, &RealGhClient).unwrap();
            assert_eq!(
                got.iter()
                    .map(|o| (o.login.as_str(), o.enabled))
                    .collect::<Vec<_>>(),
                [("acme", false), ("beta", true)]
            );
        }
        "list_then_runner" => {
            seed(&db);
            list_orgs_with(&db, &RealGhClient).unwrap();
            let _ = rt.block_on(crate::gh::runner::run(&[
                "api".to_string(),
                "user".to_string(),
            ]));
        }
        "list_then_client" => {
            seed(&db);
            list_orgs_with(&db, &RealGhClient).unwrap();
            let _ = rt.block_on(RealGhClient.viewer());
        }
        "refresh_one_page" => {
            let got = rt.block_on(refresh_orgs_with(&db, &RealGhClient)).unwrap();
            assert_eq!(
                got.iter()
                    .map(|o| (o.login.as_str(), o.enabled))
                    .collect::<Vec<_>>(),
                [("acme", false), ("beta", false)]
            );
        }
        "refresh_two_pages" => {
            let got = rt.block_on(refresh_orgs_with(&db, &RealGhClient)).unwrap();
            assert_eq!(got.len(), 101);
        }
        other => panic!("unknown op {other}"),
    }
    let _ = std::fs::remove_dir_all(dir);
}
