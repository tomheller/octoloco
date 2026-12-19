//! #123 (U9 part 8): `get_pr_detail` also returns the PR's stored changed
//! files (path, additions, deletions, status) ordered by path, an empty
//! list when none are stored, and a truncation flag from
//! `pull_request.changed_files`; it still reads SQLite only and starts no
//! gh; the bindings expose the files and the flag.

use super::*;
use crate::db::discovery::{DiscoveryBatch, PrRow, RepoRow};
use std::path::PathBuf;

const REPO: &str = "R_kgDODetailFiles";
const PR: &str = "PR_kwDODetailFiles0001";
const BARE: &str = "PR_kwDODetailFiles0002";

struct TempDb {
    db: Db,
    dir: PathBuf,
}

impl Drop for TempDb {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn pr(node_id: &str, number: i64, changed_files: Option<i64>) -> PrRow {
    PrRow {
        node_id: node_id.into(),
        repo_node_id: REPO.into(),
        number,
        title: format!("PR {number}"),
        body: None,
        url: format!("https://github.com/acme/widgets/pull/{number}"),
        author_login: Some("alice".into()),
        state: "OPEN".into(),
        is_draft: false,
        head_ref: None,
        head_sha: None,
        base_ref: None,
        review_decision: None,
        mergeable: None,
        merge_state_status: None,
        ci_state: None,
        additions: None,
        deletions: None,
        changed_files,
        created_at: "2026-11-01T10:00:00Z".into(),
        remote_updated_at: "2026-11-02T10:00:00Z".into(),
        closed_at: None,
        merged_at: None,
        participants: vec![],
        labels: vec![],
    }
}

/// PR (changed_files unknown) and BARE (none stored), no files yet.
fn temp_db(tag: &str) -> TempDb {
    let dir = std::env::temp_dir().join(format!("octoloco-a123-{tag}-{}", std::process::id()));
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
    db.upsert_discovery(
        1,
        &DiscoveryBatch {
            repos: vec![RepoRow {
                node_id: REPO.into(),
                name: "widgets".into(),
                full_name: "acme/widgets".into(),
                default_branch: None,
                is_archived: false,
            }],
            prs: vec![pr(PR, 1, None), pr(BARE, 2, None)],
        },
    )
    .unwrap();
    TempDb { db, dir }
}

fn row(path: &str, additions: u32, deletions: u32, status: &str) -> PrFileRow {
    PrFileRow {
        path: path.into(),
        additions,
        deletions,
        status: status.into(),
    }
}

fn file(path: &str, additions: u32, deletions: u32, status: &str) -> PrFile {
    PrFile {
        path: path.into(),
        additions,
        deletions,
        status: status.into(),
    }
}

fn set_total(db: &Db, pr_id: &str, total: Option<i64>) {
    db.write(|c| {
        c.execute(
            "UPDATE pull_request SET changed_files = ?2 WHERE node_id = ?1",
            rusqlite::params![pr_id, total],
        )?;
        Ok(())
    })
    .unwrap();
}

fn store(db: &Db, n: usize) {
    let rows: Vec<PrFileRow> = (0..n)
        .map(|i| row(&format!("src/f{i:03}.rs"), 1, 0, "modified"))
        .collect();
    db.store_pr_files(PR, &rows).unwrap();
}

// --- clause 1: stored files with path, additions and deletions; empty when none ---

#[test]
fn u9_123_files_come_back_in_path_order_with_their_numbers() {
    let t = temp_db("order");
    t.db.store_pr_files(
        PR,
        &[
            row("src/z.rs", 10, 2, "modified"),
            row("README.md", 1, 0, "added"),
            row("src/a.rs", 0, 7, "removed"),
        ],
    )
    .unwrap();
    set_total(&t.db, PR, Some(3));
    let v = get_pr_detail_with(&t.db, PR).unwrap();
    assert_eq!(
        v.files,
        [
            file("README.md", 1, 0, "added"),
            file("src/a.rs", 0, 7, "removed"),
            file("src/z.rs", 10, 2, "modified"),
        ]
    );
    assert_eq!(v.files_total, Some(3));
    assert!(!v.files_truncated);
}

#[test]
fn u9_123_a_pr_without_stored_files_has_an_empty_list() {
    let t = temp_db("empty");
    store(&t.db, 2);
    let v = get_pr_detail_with(&t.db, BARE).unwrap();
    assert!(v.files.is_empty());
    assert_eq!(v.files_total, None);
    assert!(!v.files_truncated);
    // Only that PR's files: the other PR's rows do not leak in.
    assert_eq!(get_pr_detail_with(&t.db, PR).unwrap().files.len(), 2);
}

// --- the truncated flag ---

#[test]
fn u9_123_truncated_when_github_reports_more_files_than_are_stored() {
    let t = temp_db("trunc");
    store(&t.db, 100);
    set_total(&t.db, PR, Some(250));
    let v = get_pr_detail_with(&t.db, PR).unwrap();
    assert_eq!(v.files.len(), 100);
    assert_eq!(v.files_total, Some(250));
    assert!(v.files_truncated);
}

#[test]
fn u9_123_not_truncated_when_the_total_matches_or_is_unknown() {
    let t = temp_db("not-trunc");
    store(&t.db, 4);
    set_total(&t.db, PR, Some(4));
    assert!(!get_pr_detail_with(&t.db, PR).unwrap().files_truncated);
    set_total(&t.db, PR, None);
    let v = get_pr_detail_with(&t.db, PR).unwrap();
    assert_eq!(v.files_total, None);
    assert!(!v.files_truncated);
    set_total(&t.db, BARE, Some(0));
    assert!(!get_pr_detail_with(&t.db, BARE).unwrap().files_truncated);
}

#[test]
fn u9_123_files_truncated_compares_total_with_the_stored_count() {
    assert!(files_truncated(Some(250), 100));
    assert!(files_truncated(Some(1), 0));
    assert!(!files_truncated(Some(100), 100));
    assert!(!files_truncated(Some(0), 0));
    assert!(!files_truncated(None, 0));
    assert!(!files_truncated(None, 5));
}

#[test]
fn u9_123_a_negative_stored_total_is_a_database_code() {
    let t = temp_db("negative");
    set_total(&t.db, PR, Some(-1));
    assert_eq!(get_pr_detail_with(&t.db, PR), Err(DetailError::Database));
}

// --- clause 2: SQLite only; no gh process, shown by a logging fake gh first on PATH ---

const FAKE_DIR_VAR: &str = "OCTOLOCO_A123_FAKE_GH_DIR";
const OP_VAR: &str = "OCTOLOCO_A123_OP";
const CHILD: &str = "commands::detail::detail_files_tests::u9_123_child_runs_an_op_under_a_fake_gh";

/// Runs `op` in a child copy of this test binary whose PATH starts with a
/// fake `gh` that logs every argv. Fake token, dead proxy. Returns every
/// logged call.
fn gh_calls_while(op: &str) -> Vec<String> {
    let dir =
        std::env::temp_dir().join(format!("octoloco-a123-fake-gh-{op}-{}", std::process::id()));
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
        .env("GH_TOKEN", "fake_token_for_a123")
        .env("GITHUB_TOKEN", "fake_token_for_a123")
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
fn u9_123_reading_files_never_starts_a_fake_gh_on_path() {
    let calls = gh_calls_while("read");
    assert!(calls.is_empty(), "get_pr_detail started gh: {calls:?}");
}

/// Control: the same child, reading then starting gh, is caught.
#[test]
fn u9_123_the_fake_gh_catches_a_read_that_starts_gh() {
    let calls = gh_calls_while("read_then_gh");
    assert_eq!(calls, ["gh api --hostname github.com user"]);
}

/// Runs only as the child of the u9_123 fake-gh tests.
#[test]
#[ignore = "child process of the u9_123 fake-gh tests"]
fn u9_123_child_runs_an_op_under_a_fake_gh() {
    let (Some(_), Some(op)) = (std::env::var_os(FAKE_DIR_VAR), std::env::var_os(OP_VAR)) else {
        return;
    };
    let t = temp_db("child");
    store(&t.db, 3);
    set_total(&t.db, PR, Some(5));
    let read = || {
        let v = get_pr_detail_with(&t.db, PR).unwrap();
        assert_eq!(v.files.len(), 3);
        assert!(v.files_truncated);
        assert!(get_pr_detail_with(&t.db, BARE).unwrap().files.is_empty());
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

// --- clause 3: the bindings expose the files and the truncated flag ---

#[test]
fn u9_123_bindings_expose_the_files_and_the_truncated_flag() {
    let path = std::env::temp_dir().join(format!(
        "octoloco-a123-registered-{}.ts",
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
            "files: PrFile[]",
            "files_total: number | null",
            "files_truncated: boolean",
            "export type PrFile = {",
            "additions: number",
            "deletions: number",
        ] {
            assert!(ts.contains(needle), "bindings lack {needle}");
        }
    }
}

fn derive_row(db: &Db, pr_id: &str, reason: &str, reasons_json: Option<&str>) {
    db.write(|c| {
        c.execute(
            "INSERT INTO pr_derived (pr_id, my_role, bucket, reason, reasons_json, computed_at)
             VALUES (?1, 'REVIEWER', 'NEEDS_ME', ?2, COALESCE(?3, '[]'), 't')",
            rusqlite::params![pr_id, reason, reasons_json],
        )?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn why_here_detail_lists_every_stored_reason_in_order() {
    let t = temp_db("reasons");
    derive_row(
        &t.db,
        PR,
        "REVIEW_REQUESTED",
        Some(r#"["REVIEW_REQUESTED","CI_FAILING","UNRESOLVED_THREADS"]"#),
    );
    let v = get_pr_detail_with(&t.db, PR).unwrap();
    assert_eq!(
        v.reasons,
        ["REVIEW_REQUESTED", "CI_FAILING", "UNRESOLVED_THREADS"]
    );
    // The other PR has no derived row, so no reasons (and no error).
    assert!(get_pr_detail_with(&t.db, BARE).unwrap().reasons.is_empty());
}

#[test]
fn why_here_detail_ignores_reason_text_that_is_not_a_list_of_strings() {
    let t = temp_db("badreasons");
    derive_row(&t.db, PR, "DRAFT", Some("{not json"));
    assert!(get_pr_detail_with(&t.db, PR).unwrap().reasons.is_empty());
}
