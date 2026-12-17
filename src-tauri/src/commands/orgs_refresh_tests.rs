//! R4 (#114): `refresh_orgs` returns at once with the stored orgs and runs
//! no gh in the request path; a background task fetches the viewer's orgs,
//! stores them and emits `orgs://refreshed` carrying only success or a
//! typed error code. `list_orgs` stays database only (the S5 tests in
//! `orgs_tests.rs` cover it, unmodified).

use super::*;
use serde_json::json;
use std::path::PathBuf;
use std::sync::Mutex;

const SECRET: &str = "ghp_SECRET_TOKEN_stderr_0123456789abcdef";

/// A fresh file-backed Db (the read pool needs a file) unique to `tag`.
fn file_db(tag: &str) -> (Arc<Db>, PathBuf) {
    let dir = std::env::temp_dir().join(format!("octoloco-a114-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    (Arc::new(Db::open(&dir.join("t.db")).unwrap()), dir)
}

fn logins(orgs: &[Org]) -> Vec<(&str, bool)> {
    orgs.iter().map(|o| (o.login.as_str(), o.enabled)).collect()
}

/// A scripted gh client for the viewer and one org page.
struct ScriptedGh {
    viewer: Result<Value, GhError>,
    orgs: Result<Value, GhError>,
}

impl ScriptedGh {
    fn ok(me: &str, orgs: &[&str]) -> Self {
        Self {
            viewer: Ok(json!({ "login": me })),
            orgs: Ok(Value::Array(
                orgs.iter()
                    .map(|l| json!({ "login": l, "id": 1 }))
                    .collect(),
            )),
        }
    }
}

impl GhClient for ScriptedGh {
    async fn auth_status(&self) -> Result<String, GhError> {
        Err(GhError::Forbidden("unexpected".into()))
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        self.viewer.clone()
    }
    async fn graphql(&self, _q: &str, _v: &[(&str, &str)]) -> Result<Value, GhError> {
        Err(GhError::Forbidden("unexpected".into()))
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        Err(GhError::Forbidden("unexpected".into()))
    }
    async fn my_teams(&self, _page: u32) -> Result<Value, GhError> {
        Err(GhError::Forbidden("unexpected".into()))
    }
}

impl OrgsClient for ScriptedGh {
    async fn viewer_orgs_page(&self, _page: u32) -> Result<Value, GhError> {
        self.orgs.clone()
    }
}

/// Records every `orgs://refreshed` payload as JSON.
#[derive(Clone, Default)]
struct Recorder(Arc<Mutex<Vec<Value>>>);

impl EventSink for Recorder {
    fn emit<E: Event + Serialize + Clone>(&self, event: &E) {
        self.0
            .lock()
            .unwrap()
            .push(serde_json::to_value(event).unwrap());
    }
}

impl Recorder {
    fn events(&self) -> Vec<Value> {
        self.0.lock().unwrap().clone()
    }
}

/// A spawner that keeps the background task without running it.
#[derive(Clone, Default)]
struct Held(Arc<Mutex<Vec<BoxedSync>>>);

impl Held {
    fn spawner(&self) -> impl FnOnce(BoxedSync) + use<> {
        let held = Arc::clone(&self.0);
        move |f| held.lock().unwrap().push(f)
    }

    fn run_all(&self) -> usize {
        let tasks = std::mem::take(&mut *self.0.lock().unwrap());
        let n = tasks.len();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        for t in tasks {
            rt.block_on(t);
        }
        n
    }
}

// --- clause 1: refresh returns at once; nothing runs in the request path ---

#[test]
fn r4_114_c1_refresh_returns_before_the_fetch_runs() {
    let (db, dir) = file_db("held");
    let ran = Arc::new(Mutex::new(false));
    let flag = Arc::clone(&ran);
    let held = Held::default();
    let sink = Recorder::default();
    let bg = Arc::clone(&db);
    refresh_in_background(
        async move {
            *flag.lock().unwrap() = true;
            refresh_orgs_with(&bg, &ScriptedGh::ok("octo", &["acme"])).await
        },
        sink.clone(),
        held.spawner(),
    );
    assert!(!*ran.lock().unwrap(), "the fetch ran in the request path");
    assert!(sink.events().is_empty());
    assert_eq!(list_orgs_with(&db, &ScriptedGh::ok("x", &[])), Ok(vec![]));

    assert_eq!(held.run_all(), 1);
    assert!(*ran.lock().unwrap());
    let got = list_orgs_with(&db, &ScriptedGh::ok("x", &[])).unwrap();
    assert_eq!(logins(&got), [("acme", false)]);
    assert_eq!(sink.events(), vec![json!({ "ok": true, "error": null })]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn r4_114_c1_start_refresh_returns_the_stored_orgs_at_once() {
    let (db, dir) = file_db("stored");
    db.upsert_viewer_orgs("octo", &["acme", "beta"]).unwrap();
    db.set_org_enabled("beta", true).unwrap();
    let held = Held::default();
    let sink = Recorder::default();
    let got = start_refresh_orgs(&db, sink.clone(), held.spawner()).unwrap();
    assert_eq!(logins(&got), [("acme", false), ("beta", true)]);
    assert!(sink.events().is_empty(), "nothing emitted before the fetch");
    // The background task is handed off, not run.
    assert_eq!(held.0.lock().unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn r4_114_c1_refresh_does_not_wait_for_a_slow_fetch_on_a_real_runtime() {
    let (db, dir) = file_db("slow");
    let sink = Recorder::default();
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let handle = rt.handle().clone();
    let bg = Arc::clone(&db);
    refresh_in_background(
        async move {
            let _ = rx.await;
            refresh_orgs_with(&bg, &ScriptedGh::ok("octo", &["acme"])).await
        },
        sink.clone(),
        move |f| {
            handle.spawn(f);
        },
    );
    assert!(sink.events().is_empty());
    tx.send(()).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while sink.events().is_empty() {
        assert!(std::time::Instant::now() < deadline, "no orgs://refreshed");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(sink.events(), vec![json!({ "ok": true, "error": null })]);
    assert_eq!(
        list_orgs_with(&db, &ScriptedGh::ok("x", &[]))
            .unwrap()
            .len(),
        1
    );
    drop(rt);
    let _ = std::fs::remove_dir_all(dir);
}

// --- clause 2: the event carries only success or a typed code ---

#[test]
fn r4_114_c2_a_failed_fetch_emits_only_its_code_and_stores_nothing() {
    let cases = [
        (GhError::NotAuthenticated, "NotAuthenticated"),
        (GhError::Network(SECRET.into()), "Network"),
        (GhError::Forbidden(SECRET.into()), "Forbidden"),
        (GhError::RateLimited { reset: 7 }, "RateLimited"),
    ];
    for (err, code) in cases {
        let (db, dir) = file_db(&format!("fail-{code}"));
        let held = Held::default();
        let sink = Recorder::default();
        let bg = Arc::clone(&db);
        let gh = ScriptedGh {
            viewer: Ok(json!({ "login": "octo" })),
            orgs: Err(err),
        };
        refresh_in_background(
            async move { refresh_orgs_with(&bg, &gh).await },
            sink.clone(),
            held.spawner(),
        );
        held.run_all();
        assert_eq!(sink.events(), vec![json!({ "ok": false, "error": code })]);
        let text = serde_json::to_string(&sink.events()).unwrap();
        assert!(!text.contains("SECRET") && !text.contains('7'), "{text}");
        assert_eq!(list_orgs_with(&db, &ScriptedGh::ok("x", &[])), Ok(vec![]));
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn r4_114_c2_the_event_payload_has_only_ok_and_error() {
    let ok = serde_json::to_value(OrgsRefreshed::from_result(&Ok::<(), _>(()))).unwrap();
    assert_eq!(ok, json!({ "ok": true, "error": null }));
    let bad = OrgsRefreshed::from_result(&Err::<(), _>(OrgsError::InvalidLogin));
    assert_eq!(
        serde_json::to_value(bad).unwrap(),
        json!({ "ok": false, "error": "InvalidLogin" })
    );
}

#[test]
fn r4_114_c2_the_event_is_registered_and_in_the_committed_bindings() {
    let path = std::env::temp_dir().join(format!(
        "octoloco-a114-registered-{}.ts",
        std::process::id()
    ));
    crate::ipc_builder()
        .export(specta_typescript::Typescript::default(), &path)
        .expect("export");
    let fresh = std::fs::read_to_string(&path).expect("read");
    let _ = std::fs::remove_file(&path);
    let committed = include_str!("../../../src/lib/bindings.ts");
    for ts in [fresh.as_str(), committed] {
        for needle in [
            "\"orgs://refreshed\"",
            "orgsRefreshed: makeEvent",
            "export type OrgsRefreshed",
            "refreshOrgs: (options?: InvokeOptions) => __TAURI_INVOKE<Org[]>(\"refresh_orgs\"",
        ] {
            assert!(ts.contains(needle), "bindings lack {needle}");
        }
    }
}

// --- clauses 1 and 2: the shipped path (RealGhClient) under a logging fake gh on PATH ---

const FAKE_DIR_VAR: &str = "OCTOLOCO_A114_FAKE_GH_DIR";
const OP_VAR: &str = "OCTOLOCO_A114_OP";
const CHILD: &str = "commands::orgs::orgs_refresh_tests::r4_114_child_runs_an_op_under_a_fake_gh";

/// Runs `op` in a child copy of this test binary whose PATH starts with a
/// fake `gh` that logs every argv and answers `api user` with a login and
/// `api user/orgs...` with two orgs. Fake token, dead proxy: nothing could
/// reach GitHub. Returns every logged call, one line each.
fn gh_calls_while(op: &str) -> Vec<String> {
    let dir =
        std::env::temp_dir().join(format!("octoloco-a114-fake-gh-{op}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("calls.log");
    let script = format!(
        "#!/bin/sh\nprintf 'gh' >> '{l}'\nfor a in \"$@\"; do printf ' %s' \"$a\" >> '{l}'; done\n\
         printf '\\n' >> '{l}'\n\
         case \"$4\" in\n\
           user) echo '{{\"login\":\"octo\"}}' ;;\n\
           user/orgs*) echo '[{{\"login\":\"acme\",\"id\":1}},{{\"login\":\"beta\",\"id\":2}}]' ;;\n\
           *) echo '[]' ;;\n\
         esac\n",
        l = log.display()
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
        .env("GH_TOKEN", "gho_fake_token_for_a114")
        .env("GITHUB_TOKEN", "gho_fake_token_for_a114")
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

#[test]
fn r4_114_c1_refresh_orgs_runs_no_gh_in_the_request_path() {
    let calls = gh_calls_while("request_path");
    assert!(
        calls.is_empty(),
        "refresh_orgs ran gh before returning: {calls:?}"
    );
}

/// The same harness sees the background task's gh reads, so the empty log
/// above is not a blind fake.
#[test]
fn r4_114_c2_the_background_task_fetches_through_the_fake_gh() {
    let calls = gh_calls_while("background");
    assert_eq!(
        calls,
        [
            "gh api --hostname github.com user",
            "gh api --hostname github.com user/orgs?per_page=100&page=1",
        ]
    );
}

/// Runs only as the child of the tests above (it needs the fake gh env).
#[test]
#[ignore = "child process of the r4_114 fake-gh tests"]
fn r4_114_child_runs_an_op_under_a_fake_gh() {
    let (Some(_), Some(op)) = (std::env::var_os(FAKE_DIR_VAR), std::env::var_os(OP_VAR)) else {
        return;
    };
    let (db, dir) = file_db("a114-child");
    let held = Held::default();
    let sink = Recorder::default();
    let got = start_refresh_orgs(&db, sink.clone(), held.spawner()).unwrap();
    assert_eq!(got, vec![]);
    match op.to_str().unwrap() {
        "request_path" => {
            assert!(sink.events().is_empty());
        }
        "background" => {
            assert_eq!(held.run_all(), 1);
            let got = list_orgs_with(&db, &RealGhClient).unwrap();
            assert_eq!(
                logins(&got),
                [("acme", false), ("beta", false), ("octo", false)]
            );
            assert_eq!(sink.events(), vec![json!({ "ok": true, "error": null })]);
        }
        other => panic!("unknown op {other}"),
    }
    let _ = std::fs::remove_dir_all(dir);
}
