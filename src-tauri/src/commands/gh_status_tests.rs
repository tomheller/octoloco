//! R4 (#113): `get_gh_status` serves the stored gh check from SQLite and
//! never starts gh; `refresh_gh_status` returns at once and a background
//! task runs the check, stores it and emits `gh://status`; a failed check
//! stores only its typed error code.

use super::*;
use crate::gh::check::RateSample;
use rusqlite::params;
use std::path::PathBuf;
use std::sync::Mutex;

const SECRET: &str = "ghp_SECRET_TOKEN_stderr_0123456789abcdef";
const AT: &str = "2026-11-21T10:00:00Z";

/// A fresh file-backed Db (the read pool needs a file) unique to `tag`.
fn file_db(tag: &str) -> (Arc<Db>, PathBuf) {
    let dir = std::env::temp_dir().join(format!("octoloco-a113-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    (Arc::new(Db::open(&dir.join("t.db")).unwrap()), dir)
}

fn ok_status() -> GhStatus {
    GhStatus {
        installed: true,
        authenticated: true,
        user: Some("octo".into()),
        scopes: vec!["read:org".into(), "repo".into()],
        has_read_org: true,
        rate_limits: vec![RateSample {
            resource: "graphql".into(),
            remaining: 4000,
            limit: 5000,
            reset: 2,
        }],
    }
}

/// Records every `gh://status` payload emitted.
#[derive(Clone, Default)]
struct Recorder(Arc<Mutex<Vec<GhStatusChanged>>>);

impl EventSink for Recorder {
    fn emit<E: Event + Serialize + Clone>(&self, event: &E) {
        let v = serde_json::to_value(event).unwrap();
        self.0
            .lock()
            .unwrap()
            .push(serde_json::from_value(v).unwrap());
    }
}

impl Recorder {
    fn events(&self) -> Vec<GhStatusChanged> {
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

    fn take(&self) -> Vec<BoxedSync> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

/// The stored row's raw columns: (installed, authenticated, user_login,
/// scopes, has_read_org, rate_limits, error_code).
type RawRow = (
    bool,
    bool,
    Option<String>,
    String,
    bool,
    String,
    Option<String>,
);

fn raw(db: &Db) -> RawRow {
    db.read(|c| {
        Ok(c.query_row(
            "SELECT installed, authenticated, user_login, scopes, has_read_org,
                    rate_limits, error_code FROM gh_status WHERE id = 1",
            [],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            },
        )?)
    })
    .unwrap()
}

// --- clause 1: get_gh_status returns the stored result from SQLite ---

#[test]
fn r4_c1_fresh_database_has_no_stored_status() {
    let (db, dir) = file_db("fresh");
    assert_eq!(get_gh_status_with(&db), Ok(None));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn r4_c1_returns_the_stored_success() {
    let (db, dir) = file_db("stored-ok");
    store_result(&db, &Ok(ok_status()), AT);
    assert_eq!(
        get_gh_status_with(&db),
        Ok(Some(StoredGhStatus {
            installed: true,
            authenticated: true,
            user: Some("octo".into()),
            scopes: vec!["read:org".into(), "repo".into()],
            has_read_org: true,
            rate_limits: ok_status().rate_limits,
            checked_at: AT.into(),
            error: None,
        }))
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn r4_c1_unknown_stored_code_comes_back_as_unknown() {
    let (db, dir) = file_db("unknown");
    db.write(|c| {
        c.execute(
            "INSERT INTO gh_status (id, installed, authenticated, user_login, scopes,
                 has_read_org, rate_limits, checked_at, error_code)
             VALUES (1, 0, 0, NULL, '[]', 0, '[]', ?1, 'SomethingNew')",
            params![AT],
        )?;
        Ok(())
    })
    .unwrap();
    let got = get_gh_status_with(&db).unwrap().unwrap();
    assert_eq!(got.error, Some(StoredGhError::Unknown));
    assert!(
        !serde_json::to_string(&got)
            .unwrap()
            .contains("SomethingNew")
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn r4_c1_from_stored_accepts_exact_names_only() {
    assert_eq!(
        StoredGhError::from_stored("RateLimited"),
        StoredGhError::Code(CheckGhError::RateLimited)
    );
    for s in ["ratelimited", " RateLimited", "Rate Limited", "", SECRET] {
        assert_eq!(StoredGhError::from_stored(s), StoredGhError::Unknown, "{s}");
    }
}

// --- clause 2: refresh_gh_status returns at once; the background task checks, stores and emits ---

#[test]
fn r4_c2_refresh_returns_before_the_check_runs() {
    let (db, dir) = file_db("held");
    let ran = Arc::new(Mutex::new(false));
    let held = Held::default();
    let sink = Recorder::default();
    let flag = Arc::clone(&ran);
    refresh_with(
        Arc::clone(&db),
        async move {
            *flag.lock().unwrap() = true;
            Ok(ok_status())
        },
        sink.clone(),
        || AT.to_string(),
        held.spawner(),
    );
    // Returned: the check has not run, nothing is stored, nothing emitted.
    assert!(!*ran.lock().unwrap());
    assert_eq!(get_gh_status_with(&db), Ok(None));
    assert!(sink.events().is_empty());

    // The background task does the rest.
    let tasks = held.take();
    assert_eq!(tasks.len(), 1);
    for t in tasks {
        rt().block_on(t);
    }
    assert!(*ran.lock().unwrap());
    let stored = get_gh_status_with(&db).unwrap().unwrap();
    assert_eq!(stored.user.as_deref(), Some("octo"));
    assert_eq!(stored.checked_at, AT);
    assert_eq!(sink.events(), vec![GhStatusChanged { status: stored }]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn r4_c2_refresh_does_not_wait_for_a_slow_check_on_a_real_runtime() {
    let (db, dir) = file_db("slow");
    let sink = Recorder::default();
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let handle = rt.handle().clone();
    refresh_with(
        Arc::clone(&db),
        async move {
            let _ = rx.await;
            Ok(ok_status())
        },
        sink.clone(),
        || AT.to_string(),
        move |f| {
            handle.spawn(f);
        },
    );
    // The check is still blocked, yet refresh has returned.
    assert_eq!(get_gh_status_with(&db), Ok(None));
    assert!(sink.events().is_empty());
    tx.send(()).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while sink.events().is_empty() {
        assert!(std::time::Instant::now() < deadline, "no gh://status event");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let stored = get_gh_status_with(&db).unwrap().unwrap();
    assert_eq!(sink.events(), vec![GhStatusChanged { status: stored }]);
    drop(rt);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn r4_c2_a_later_refresh_replaces_the_stored_result() {
    let (db, dir) = file_db("replace");
    store_result(&db, &Ok(ok_status()), AT);
    let held = Held::default();
    let sink = Recorder::default();
    refresh_with(
        Arc::clone(&db),
        async { Err(CheckGhError::NotAuthenticated) },
        sink.clone(),
        || "2026-11-21T11:00:00Z".to_string(),
        held.spawner(),
    );
    for t in held.take() {
        rt().block_on(t);
    }
    let got = get_gh_status_with(&db).unwrap().unwrap();
    assert_eq!(
        got.error,
        Some(StoredGhError::Code(CheckGhError::NotAuthenticated))
    );
    assert_eq!(got.user, None);
    assert_eq!(got.checked_at, "2026-11-21T11:00:00Z");
    assert_eq!(sink.events().len(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

// --- clause 3: a failed check stores only the typed error code ---

#[test]
fn r4_c3_every_failure_stores_only_its_code() {
    let all = [
        CheckGhError::GhMissing,
        CheckGhError::NotAuthenticated,
        CheckGhError::RateLimited,
        CheckGhError::Network,
        CheckGhError::GraphQl,
        CheckGhError::Parse,
        CheckGhError::Forbidden,
    ];
    let (db, dir) = file_db("codes");
    for code in all {
        store_result(&db, &Ok(ok_status()), AT);
        let got = store_result(&db, &Err(code), AT);
        assert_eq!(
            raw(&db),
            (
                false,
                false,
                None,
                "[]".to_string(),
                false,
                "[]".to_string(),
                Some(code.as_str().to_string())
            ),
            "{code:?}"
        );
        assert_eq!(
            got,
            StoredGhStatus {
                installed: false,
                authenticated: false,
                user: None,
                scopes: vec![],
                has_read_org: false,
                rate_limits: vec![],
                checked_at: AT.into(),
                error: Some(StoredGhError::Code(code)),
            }
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn r4_c3_gh_error_text_never_reaches_the_store_or_the_event() {
    let (db, dir) = file_db("noleak");
    let held = Held::default();
    let sink = Recorder::default();
    let err = GhError::Network(SECRET.into());
    let code = CheckGhError::from(&err);
    refresh_with(
        Arc::clone(&db),
        async move { Err(code) },
        sink.clone(),
        || AT.to_string(),
        held.spawner(),
    );
    for t in held.take() {
        rt().block_on(t);
    }
    let dump = format!("{:?}", raw(&db));
    assert!(!dump.contains("SECRET"), "{dump}");
    let ev = serde_json::to_string(&sink.events()).unwrap();
    assert!(!ev.contains("SECRET"), "{ev}");
    assert!(ev.contains("\"Network\""), "{ev}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn r4_c3_a_status_the_store_refuses_is_stored_as_a_parse_failure() {
    let (db, dir) = file_db("refused");
    store_result(&db, &Ok(ok_status()), AT);
    let mut bad = ok_status();
    bad.scopes = vec![SECRET.into()];
    let got = store_result(&db, &Ok(bad), AT);
    assert_eq!(got.error, Some(StoredGhError::Code(CheckGhError::Parse)));
    assert_eq!(got.user, None, "no stale success kept");
    assert!(!format!("{:?}", raw(&db)).contains("SECRET"));
    let _ = std::fs::remove_dir_all(dir);
}

// --- clauses 1 and 2: with a logging fake gh first on PATH ---

const FAKE_DIR_VAR: &str = "OCTOLOCO_A113_FAKE_GH_DIR";
const OP_VAR: &str = "OCTOLOCO_A113_OP";
const CHILD: &str = "commands::gh_status::gh_status_tests::r4_113_child_runs_an_op_under_a_fake_gh";

/// Runs `op` in a child copy of this test binary whose PATH starts with a
/// fake `gh` that logs every argv, with a fake token and a dead proxy so
/// nothing could reach GitHub. Returns every logged call, one line each.
fn gh_calls_while(op: &str) -> Vec<String> {
    let dir =
        std::env::temp_dir().join(format!("octoloco-a113-fake-gh-{op}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("calls.log");
    let script = format!(
        "#!/bin/sh\nprintf 'gh' >> '{l}'\nfor a in \"$@\"; do printf ' %s' \"$a\" >> '{l}'; done\n\
         printf '\\n' >> '{l}'\necho '{{}}'\n",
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
        .env("GH_TOKEN", "gho_fake_token_for_a113")
        .env("GITHUB_TOKEN", "gho_fake_token_for_a113")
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
fn r4_113_c1_get_gh_status_never_starts_a_fake_gh_on_path() {
    let calls = gh_calls_while("get_gh_status");
    assert!(calls.is_empty(), "get_gh_status started gh: {calls:?}");
}

#[test]
fn r4_113_c2_refresh_runs_no_gh_in_the_request_path() {
    let calls = gh_calls_while("refresh_request_path");
    assert!(
        calls.is_empty(),
        "refresh ran gh before returning: {calls:?}"
    );
}

/// The harness sees gh when the background task runs the real check, so
/// the two empty logs above are not a blind fake.
#[test]
fn r4_113_c2_the_background_task_runs_the_real_check_under_the_fake() {
    let calls = gh_calls_while("refresh_background");
    assert!(!calls.is_empty(), "the background check never reached gh");
    assert!(calls.iter().all(|c| c.starts_with("gh ")), "{calls:?}");
}

/// Runs only as the child of the tests above (it needs the fake gh env).
#[test]
#[ignore = "child process of the r4_113 fake-gh tests"]
fn r4_113_child_runs_an_op_under_a_fake_gh() {
    let (Some(_), Some(op)) = (std::env::var_os(FAKE_DIR_VAR), std::env::var_os(OP_VAR)) else {
        return;
    };
    let (db, dir) = file_db("a113-child");
    let real_check = || async { check_with(&RealGhClient).await };
    match op.to_str().unwrap() {
        "get_gh_status" => {
            store_result(&db, &Ok(ok_status()), AT);
            let got = get_gh_status_with(&db).unwrap().unwrap();
            assert_eq!(got.user.as_deref(), Some("octo"));
        }
        "refresh_request_path" => {
            let held = Held::default();
            let sink = Recorder::default();
            refresh_with(
                Arc::clone(&db),
                real_check(),
                sink.clone(),
                || AT.to_string(),
                held.spawner(),
            );
            assert_eq!(held.take().len(), 1);
            assert!(sink.events().is_empty());
            assert_eq!(get_gh_status_with(&db), Ok(None));
        }
        "refresh_background" => {
            let held = Held::default();
            let sink = Recorder::default();
            refresh_with(
                Arc::clone(&db),
                real_check(),
                sink.clone(),
                || AT.to_string(),
                held.spawner(),
            );
            for t in held.take() {
                rt().block_on(t);
            }
            // The fake gh answers `{}`: the check fails with a typed code,
            // and only that code is stored.
            let got = get_gh_status_with(&db).unwrap().unwrap();
            assert!(matches!(got.error, Some(StoredGhError::Code(_))), "{got:?}");
            assert_eq!(got.user, None);
            assert!(got.scopes.is_empty() && got.rate_limits.is_empty());
            assert_eq!(sink.events(), vec![GhStatusChanged { status: got }]);
        }
        other => panic!("unknown op {other}"),
    }
    let _ = std::fs::remove_dir_all(dir);
}

// --- clause 3: registered in lib.rs and present in bindings.ts ---

#[test]
fn r4_c3_ipc_builder_registers_both_commands_and_the_event() {
    let path = std::env::temp_dir().join(format!(
        "octoloco-a113-registered-{}.ts",
        std::process::id()
    ));
    crate::ipc_builder()
        .export(specta_typescript::Typescript::default(), &path)
        .expect("export");
    let ts = std::fs::read_to_string(&path).expect("read");
    let _ = std::fs::remove_file(&path);
    for needle in [
        "getGhStatus",
        "\"get_gh_status\"",
        "refreshGhStatus",
        "\"refresh_gh_status\"",
        "\"gh://status\"",
        "ghStatus: makeEvent",
    ] {
        assert!(ts.contains(needle), "ipc builder lacks {needle}");
    }
}

#[test]
fn r4_c3_committed_bindings_expose_both_commands_and_the_event() {
    let committed = include_str!("../../../src/lib/bindings.ts");
    for needle in [
        "getGhStatus",
        "\"get_gh_status\"",
        "refreshGhStatus",
        "\"refresh_gh_status\"",
        "\"gh://status\"",
        "export type StoredGhStatus",
        "export type StoredGhError",
        "export type GhStatusReadError",
    ] {
        assert!(committed.contains(needle), "bindings.ts lacks {needle}");
    }
}
