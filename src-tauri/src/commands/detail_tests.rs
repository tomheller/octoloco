//! #116 (U9 part 1): `get_pr_detail` returns a PR's summary and its stored
//! reviews, threads, comments, check runs and events; it reads SQLite only
//! and starts no gh (a fake gh first on PATH in a child process logs zero
//! calls); it is registered and in the committed bindings; an unknown id is
//! a typed NotFound code that does not echo the id.

use super::*;
use crate::db::detail::{DetailBatch, PrDetail};
use crate::db::discovery::{DiscoveryBatch, LabelRow, ParticipantRow, PrRow, RepoRow, UserRole};
use std::path::PathBuf;

const REPO: &str = "R_kgDODetailCmd";
const PR: &str = "PR_kwDODetailCmd0001";
const OTHER: &str = "PR_kwDODetailCmd0002";
const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

struct TempDb {
    db: Db,
    dir: PathBuf,
}

impl Drop for TempDb {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn temp_db(tag: &str) -> TempDb {
    let dir = std::env::temp_dir().join(format!("octoloco-a116-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("t.db")).unwrap();
    db.write(|c| {
        c.execute("INSERT INTO account (id, login) VALUES (1, 'me')", [])?;
        c.execute(
            "INSERT INTO org (id, account_id, login, enabled) VALUES (1, 1, 'acme', 1)",
            [],
        )?;
        Ok(())
    })
    .unwrap();
    TempDb { db, dir }
}

fn pr(node_id: &str, number: i64) -> PrRow {
    PrRow {
        node_id: node_id.into(),
        repo_node_id: REPO.into(),
        number,
        title: format!("PR {number}"),
        body: Some("Fixes the widget".into()),
        url: format!("https://github.com/acme/widgets/pull/{number}"),
        author_login: Some("alice".into()),
        state: "OPEN".into(),
        is_draft: true,
        head_ref: Some("feature/widget".into()),
        head_sha: Some(SHA.into()),
        base_ref: Some("main".into()),
        review_decision: Some("CHANGES_REQUESTED".into()),
        mergeable: Some("MERGEABLE".into()),
        merge_state_status: None,
        ci_state: Some("FAILURE".into()),
        additions: Some(3),
        deletions: Some(1),
        changed_files: Some(2),
        created_at: "2026-11-01T10:00:00Z".into(),
        remote_updated_at: "2026-11-02T10:00:00Z".into(),
        closed_at: None,
        merged_at: None,
        participants: vec![
            ParticipantRow::User {
                login: "alice".into(),
                role: UserRole::Author,
            },
            ParticipantRow::User {
                login: "bob".into(),
                role: UserRole::ReviewRequested,
            },
            ParticipantRow::TeamReviewRequest {
                org: "acme".into(),
                slug: "core".into(),
            },
        ],
        labels: vec![
            LabelRow {
                name: "bug".into(),
                color: Some("d73a4a".into()),
            },
            LabelRow {
                name: "area/ui".into(),
                color: None,
            },
        ],
    }
}

fn comment(id: &str, at: &str) -> CommentRow {
    CommentRow {
        id: id.into(),
        author_login: Some("bob".into()),
        body: Some(format!("comment {id}")),
        url: Some(format!("https://github.com/acme/widgets/pull/1#{id}")),
        created_at: at.into(),
    }
}

/// Stores two PRs (only the first with detail) and returns the detail.
fn seed(db: &Db) -> PrDetail {
    let batch = DiscoveryBatch {
        repos: vec![RepoRow {
            node_id: REPO.into(),
            name: "widgets".into(),
            full_name: "acme/widgets".into(),
            default_branch: None,
            is_archived: false,
        }],
        prs: vec![pr(PR, 1), pr(OTHER, 2)],
    };
    db.upsert_discovery(1, &batch).unwrap();
    let d = PrDetail {
        pr_node_id: PR.into(),
        reviews: vec![ReviewRow {
            id: "PRR_1".into(),
            author_login: Some("bob".into()),
            state: "CHANGES_REQUESTED".into(),
            commit_sha: Some(SHA.into()),
            submitted_at: Some("2026-11-02T09:00:00Z".into()),
        }],
        threads: vec![ThreadRow {
            id: "PRRT_1".into(),
            path: Some("src/widget.rs".into()),
            line: Some(42),
            is_resolved: false,
            is_outdated: true,
            comments: vec![
                comment("PRRC_1", "2026-11-02T09:01:00Z"),
                comment("PRRC_2", "2026-11-02T09:02:00Z"),
            ],
        }],
        comments: vec![comment("IC_1", "2026-11-02T08:00:00Z")],
        check_runs: vec![CheckRunRow {
            id: "CR_1".into(),
            head_sha: SHA.into(),
            name: "build".into(),
            status: Some("COMPLETED".into()),
            conclusion: Some("FAILURE".into()),
            is_required: Some(true),
            details_url: Some("https://github.com/acme/widgets/runs/1".into()),
            completed_at: Some("2026-11-02T09:30:00Z".into()),
        }],
        events: vec![EventRow {
            id: "EV_1".into(),
            kind: "REVIEW".into(),
            actor_login: Some("bob".into()),
            actor_is_bot: false,
            occurred_at: "2026-11-02T09:00:00Z".into(),
            head_sha: Some(SHA.into()),
            payload: Some(r#"{"state":"CHANGES_REQUESTED"}"#.into()),
        }],
    };
    db.write(|c| {
        detail::store_detail(
            c,
            &DetailBatch {
                prs: vec![d.clone()],
            },
            "2026-11-02T10:00:00Z",
        )
    })
    .unwrap();
    db.read(|c| detail::load_detail(c, PR)).unwrap().unwrap()
}

// --- clause 1: the summary fields and the stored reviews, threads, comments, check runs and events ---

#[test]
fn u9_get_pr_detail_returns_the_summary_and_every_stored_detail_list() {
    let t = temp_db("full");
    let stored = seed(&t.db);
    let v = get_pr_detail_with(&t.db, PR).unwrap();
    let s = &v.summary;
    assert_eq!(s.node_id, PR);
    assert_eq!(s.repo_full_name, "acme/widgets");
    assert_eq!(s.number, 1);
    assert_eq!(s.title, "PR 1");
    assert_eq!(s.body.as_deref(), Some("Fixes the widget"));
    assert_eq!(s.url, "https://github.com/acme/widgets/pull/1");
    assert_eq!(s.author_login.as_deref(), Some("alice"));
    assert_eq!(s.state, "OPEN");
    assert!(s.is_draft);
    assert_eq!(s.head_ref.as_deref(), Some("feature/widget"));
    assert_eq!(s.head_sha.as_deref(), Some(SHA));
    assert_eq!(s.base_ref.as_deref(), Some("main"));
    assert_eq!(s.review_decision.as_deref(), Some("CHANGES_REQUESTED"));
    assert_eq!(s.mergeable.as_deref(), Some("MERGEABLE"));
    assert_eq!(s.ci_state.as_deref(), Some("FAILURE"));
    assert_eq!(s.created_at, "2026-11-01T10:00:00Z");
    assert_eq!(s.remote_updated_at, "2026-11-02T10:00:00Z");
    assert_eq!(s.labels, ["area/ui", "bug"]);
    let parts: Vec<_> = s
        .participants
        .iter()
        .map(|p| (p.login.as_str(), p.role.as_str(), p.is_team))
        .collect();
    assert_eq!(
        parts,
        [
            ("alice", "AUTHOR", false),
            ("acme/core", "REVIEW_REQUESTED", true),
            ("bob", "REVIEW_REQUESTED", false),
        ]
    );

    // Every list equals db::load_detail's, field for field.
    let want_reviews: Vec<Review> = stored.reviews.into_iter().map(Review::from).collect();
    assert_eq!(v.reviews, want_reviews);
    assert_eq!(v.reviews[0].state, "CHANGES_REQUESTED");
    let want_threads: Vec<Thread> = stored
        .threads
        .into_iter()
        .map(|t| Thread::try_from(t).unwrap())
        .collect();
    assert_eq!(v.threads, want_threads);
    assert_eq!(v.threads[0].line, Some(42));
    assert!(v.threads[0].is_outdated && !v.threads[0].is_resolved);
    let ids: Vec<_> = v.threads[0]
        .comments
        .iter()
        .map(|c| c.id.as_str())
        .collect();
    assert_eq!(ids, ["PRRC_1", "PRRC_2"]);
    let want_comments: Vec<Comment> = stored.comments.into_iter().map(Comment::from).collect();
    assert_eq!(v.comments, want_comments);
    assert_eq!(v.comments[0].id, "IC_1");
    let want_checks: Vec<CheckRun> = stored.check_runs.into_iter().map(CheckRun::from).collect();
    assert_eq!(v.check_runs, want_checks);
    assert_eq!(v.check_runs[0].is_required, Some(true));
    let want_events: Vec<Event> = stored.events.into_iter().map(Event::from).collect();
    assert_eq!(v.events, want_events);
    assert_eq!(v.events[0].kind, "REVIEW");
}

#[test]
fn u9_a_stored_pr_without_detail_returns_its_summary_and_empty_lists() {
    let t = temp_db("bare");
    seed(&t.db);
    let v = get_pr_detail_with(&t.db, OTHER).unwrap();
    assert_eq!(v.summary.number, 2);
    assert!(v.reviews.is_empty() && v.threads.is_empty() && v.comments.is_empty());
    assert!(v.check_runs.is_empty() && v.events.is_empty());
}

// --- clause 3 (part): an unknown pr_id is a typed NotFound that does not echo the id ---

#[test]
fn u9_unknown_pr_id_is_a_not_found_code_that_does_not_echo_the_id() {
    let t = temp_db("missing");
    seed(&t.db);
    let unknown = "PR_kwDOUnknownSecret999";
    let err = get_pr_detail_with(&t.db, unknown).unwrap_err();
    assert_eq!(err, DetailError::NotFound);
    let wire = serde_json::to_string(&err).unwrap();
    assert_eq!(wire, "\"NotFound\"");
    assert!(!wire.contains(unknown) && !format!("{err:?}").contains(unknown));
    for odd in ["", "not a node id", "'; DROP TABLE pull_request; --"] {
        assert_eq!(get_pr_detail_with(&t.db, odd), Err(DetailError::NotFound));
    }
    // Nothing was written or removed.
    assert!(get_pr_detail_with(&t.db, PR).is_ok());
}

// --- clause 2: SQLite only; no gh process, shown by a logging fake gh first on PATH ---

const FAKE_DIR_VAR: &str = "OCTOLOCO_A116_FAKE_GH_DIR";
const OP_VAR: &str = "OCTOLOCO_A116_OP";
const CHILD: &str = "commands::detail::detail_tests::u9_child_runs_an_op_under_a_fake_gh";

/// Runs `op` in a child copy of this test binary whose PATH starts with a
/// fake `gh` that logs every argv and answers `{}`. The child gets a fake
/// token and a dead proxy. Returns every logged call.
fn gh_calls_while(op: &str) -> Vec<String> {
    let dir =
        std::env::temp_dir().join(format!("octoloco-a116-fake-gh-{op}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("calls.log");
    let script = format!(
        "#!/bin/sh\nprintf 'gh' >> '{l}'\nfor a in \"$@\"; do printf ' %s' \"$a\" >> '{l}'; done\n\
         printf '\\n' >> '{l}'\necho '{{\"login\":\"octo\"}}'\n",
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
        .env("GH_TOKEN", "fake_token_for_a116")
        .env("GITHUB_TOKEN", "fake_token_for_a116")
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
fn u9_get_pr_detail_never_starts_a_fake_gh_on_path() {
    let calls = gh_calls_while("read");
    assert!(calls.is_empty(), "get_pr_detail started gh: {calls:?}");
}

/// Control: the same child, reading then starting gh through the real
/// client, is caught by the fake, so the test above would fail if
/// get_pr_detail started gh.
#[test]
fn u9_the_fake_gh_catches_a_read_that_starts_gh() {
    let calls = gh_calls_while("read_then_gh");
    assert_eq!(calls, ["gh api --hostname github.com user"]);
}

/// Runs only as the child of the u9 fake-gh tests.
#[test]
#[ignore = "child process of the u9 fake-gh tests"]
fn u9_child_runs_an_op_under_a_fake_gh() {
    let (Some(_), Some(op)) = (std::env::var_os(FAKE_DIR_VAR), std::env::var_os(OP_VAR)) else {
        return;
    };
    let t = temp_db("child");
    seed(&t.db);
    let read = || {
        assert_eq!(get_pr_detail_with(&t.db, PR).unwrap().summary.number, 1);
        assert!(get_pr_detail_with(&t.db, OTHER).is_ok());
        assert_eq!(
            get_pr_detail_with(&t.db, "PR_kwDONope"),
            Err(DetailError::NotFound)
        );
    };
    match op.to_str().unwrap() {
        "read" => read(),
        "read_then_gh" => {
            read();
            use crate::gh::client::{GhClient, RealGhClient};
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let _ = rt.block_on(RealGhClient.viewer());
        }
        other => panic!("unknown op {other}"),
    }
}

// --- clause 3: registered in lib.rs and present in the committed bindings ---

#[test]
fn u9_get_pr_detail_is_registered_and_in_the_committed_bindings() {
    let path = std::env::temp_dir().join(format!(
        "octoloco-a116-detail-registered-{}.ts",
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
        for needle in [
            "getPrDetail: (prId: string, options?: InvokeOptions) => __TAURI_INVOKE<PrDetailView_Serialize>(\"get_pr_detail\"",
            "export type PrDetailView_Serialize =",
            "export type PrSummary_Serialize =",
            "export type DetailError =",
            "\"NotFound\" | ",
        ] {
            assert!(ts.contains(needle), "{needle} missing from bindings");
        }
    }
    assert_eq!(fresh, committed, "run UPDATE_BINDINGS=1 cargo test");
}
