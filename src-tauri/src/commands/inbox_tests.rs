//! #58 (I1, I2, R4): the `inbox_list` / `inbox_counts` commands answer from
//! SQLite only, through the inbox module's queries, as the stored viewer;
//! they never start gh (proved by a fake `gh` first on PATH in a child
//! process logging zero calls); errors are codes only; and the commands
//! are in the generated bindings.

use super::*;
use crate::db::discovery::{DiscoveryBatch, PrRow, RepoRow};
use std::path::{Path, PathBuf};

const REPO: &str = "R_kgDOInboxCmd";

struct TempDb {
    db: Db,
    dir: PathBuf,
}

impl Drop for TempDb {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A fresh file-backed Db (the read pool needs a file) unique to `tag`,
/// with an account (login `me`) and one org but no PRs.
fn temp_db(tag: &str) -> TempDb {
    let dir = std::env::temp_dir().join(format!("octoloco-a58-{tag}-{}", std::process::id()));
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

fn pr_id(n: i64) -> String {
    format!("PR_kwDOInboxCmd{n:04}")
}

fn pr(n: i64, updated: &str) -> PrRow {
    PrRow {
        node_id: pr_id(n),
        repo_node_id: REPO.into(),
        number: n,
        title: format!("PR {n}"),
        body: None,
        url: format!("https://github.com/acme/widgets/pull/{n}"),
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
        changed_files: None,
        created_at: "2026-10-01T00:00:00Z".into(),
        remote_updated_at: updated.into(),
        closed_at: None,
        merged_at: None,
        participants: vec![],
        labels: vec![],
    }
}

/// Seeds four derived PRs:
/// 1 NEEDS_ME (urgency 100), 2 WAITING, 3 NEEDS_ME (urgency 50) pinned,
/// 4 NEEDS_ME marked DONE with no later activity.
fn seed(db: &Db) {
    let batch = DiscoveryBatch {
        repos: vec![RepoRow {
            node_id: REPO.into(),
            name: "widgets".into(),
            full_name: "acme/widgets".into(),
            default_branch: None,
            is_archived: false,
        }],
        prs: vec![
            pr(1, "2026-11-01T10:00:00Z"),
            pr(2, "2026-11-02T10:00:00Z"),
            pr(3, "2026-11-03T10:00:00Z"),
            pr(4, "2026-11-04T10:00:00Z"),
        ],
    };
    db.upsert_discovery(1, &batch).unwrap();
    db.write(|c| {
        for (n, bucket, reason, urgency) in [
            (1, "NEEDS_ME", "REVIEW_REQUESTED", 100),
            (2, "WAITING", "AWAITING_REVIEWERS", 0),
            (3, "NEEDS_ME", "CI_FAILING", 50),
            (4, "NEEDS_ME", "REVIEW_REQUESTED", 100),
        ] {
            c.execute(
                "INSERT INTO pr_derived (pr_id, my_role, bucket, reason, urgency, computed_at)
                 VALUES (?1, 'REVIEWER', ?2, ?3, ?4, '2026-11-05T00:00:00Z')",
                rusqlite::params![pr_id(n), bucket, reason, urgency],
            )?;
        }
        c.execute(
            "INSERT INTO pr_local_state (pr_id, pinned) VALUES (?1, 1)",
            [pr_id(3)],
        )?;
        c.execute(
            "INSERT INTO pr_local_state (pr_id, disposition, done_at, handled_until)
             VALUES (?1, 'DONE', '2026-11-05T00:00:00Z', '2026-11-05T00:00:00Z')",
            [pr_id(4)],
        )?;
        Ok(())
    })
    .unwrap();
}

fn ids(rows: &[InboxRow]) -> Vec<String> {
    rows.iter().map(|r| r.node_id.clone()).collect()
}

fn me_row(db: &Db) -> Option<String> {
    use rusqlite::OptionalExtension;
    db.read(|c| {
        Ok(
            c.query_row("SELECT login FROM me WHERE id = 1", [], |r| r.get(0))
                .optional()?,
        )
    })
    .unwrap()
}

fn repo_id(db: &Db) -> i32 {
    db.read(|c| Ok(c.query_row("SELECT id FROM repo", [], |r| r.get(0))?))
        .unwrap()
}

// --- R4 clause 2 (#58): inbox_list and inbox_counts return the inbox module's buckets from SQLite only and never start gh ---

#[test]
fn r4_c2_inbox_list_returns_each_bucket_from_sqlite() {
    let t = temp_db("list");
    seed(&t.db);
    let list = |b| ids(&inbox_list_with(&t.db, b, None).unwrap());
    assert_eq!(list(Bucket::NeedsMe), [pr_id(3), pr_id(1)], "pinned first");
    assert_eq!(list(Bucket::Waiting), [pr_id(2)]);
    assert_eq!(list(Bucket::Pinned), [pr_id(3)]);
    assert_eq!(list(Bucket::Done), [pr_id(4)]);

    let rows = inbox_list_with(&t.db, Bucket::NeedsMe, None).unwrap();
    let r = &rows[0];
    assert_eq!(r.number, 3);
    assert_eq!(r.repo_id, repo_id(&t.db));
    assert_eq!(r.bucket, "NEEDS_ME");
    assert_eq!(r.reason, "CI_FAILING");
    assert_eq!(r.urgency, 50);
    assert!(r.pinned && r.visible);
    assert_eq!(r.disposition, "INBOX");
    assert_eq!(r.url, "https://github.com/acme/widgets/pull/3");
}

#[test]
fn r4_c2_inbox_list_matches_the_inbox_module_and_filters_by_repo() {
    let t = temp_db("parity");
    seed(&t.db);
    for (b, ib) in [
        (Bucket::NeedsMe, InboxBucket::NeedsMe),
        (Bucket::Pinned, InboxBucket::Pinned),
        (Bucket::Waiting, InboxBucket::Waiting),
        (Bucket::Done, InboxBucket::Done),
    ] {
        let want: Vec<InboxRow> =
            t.db.write(|c| inbox::inbox_list(c, "me", &InboxFilter::bucket(ib)))
                .unwrap()
                .into_iter()
                .map(|i| InboxRow::try_from(i).unwrap())
                .collect();
        assert_eq!(inbox_list_with(&t.db, b, None).unwrap(), want, "{b:?}");
    }
    let rid = repo_id(&t.db);
    assert_eq!(
        inbox_list_with(&t.db, Bucket::NeedsMe, Some(rid))
            .unwrap()
            .len(),
        2
    );
    assert!(
        inbox_list_with(&t.db, Bucket::NeedsMe, Some(rid + 1))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn r4_c2_inbox_counts_returns_every_bucket_from_sqlite() {
    let t = temp_db("counts");
    seed(&t.db);
    let got = inbox_counts_with(&t.db).unwrap();
    assert_eq!(
        got,
        InboxTally {
            needs_me: 2,
            pinned: 1,
            waiting: 1,
            done: 1
        }
    );
    let want: InboxTally = t.db.write(|c| inbox::inbox_counts(c, "me")).unwrap().into();
    assert_eq!(got, want, "the inbox module's counts");
    assert_eq!(
        serde_json::to_value(got).unwrap(),
        serde_json::json!({"needs_me": 2, "pinned": 1, "waiting": 1, "done": 1})
    );
}

#[test]
fn r4_c2_commands_use_the_stored_viewer_the_hook_uses() {
    let t = temp_db("viewer");
    seed(&t.db);
    // No `me` row: the account login is the viewer (and becomes `me`).
    assert_eq!(me_row(&t.db), None);
    inbox_counts_with(&t.db).unwrap();
    assert_eq!(me_row(&t.db).as_deref(), Some("me"));
    // A stored `me` row wins over the account, exactly as in the hook.
    t.db.write(|c| {
        c.execute("UPDATE me SET login = 'carol' WHERE id = 1", [])?;
        Ok(())
    })
    .unwrap();
    let hook_me = t.db.read(inbox::store::stored_me).unwrap();
    assert_eq!(hook_me.as_deref(), Some("carol"));
    inbox_list_with(&t.db, Bucket::NeedsMe, None).unwrap();
    inbox_counts_with(&t.db).unwrap();
    assert_eq!(me_row(&t.db).as_deref(), Some("carol"));
}

#[test]
fn r4_c2_no_stored_viewer_is_a_missing_me_code_and_writes_nothing() {
    let t = temp_db("no-viewer");
    t.db.write(|c| {
        c.execute("DELETE FROM org", [])?;
        c.execute("DELETE FROM account", [])?;
        Ok(())
    })
    .unwrap();
    assert_eq!(
        inbox_list_with(&t.db, Bucket::NeedsMe, None),
        Err(InboxError::MissingMe)
    );
    assert_eq!(inbox_counts_with(&t.db), Err(InboxError::MissingMe));
    assert_eq!(me_row(&t.db), None);
}

#[test]
fn r4_c2_errors_cross_ipc_as_codes_only() {
    let t = temp_db("codes");
    seed(&t.db);
    t.db.write(|c| {
        c.execute_batch("DROP VIEW v_inbox;")?;
        Ok(())
    })
    .unwrap();
    let e = inbox_list_with(&t.db, Bucket::NeedsMe, None).unwrap_err();
    assert_eq!(e, InboxError::Database);
    assert_eq!(inbox_counts_with(&t.db), Err(InboxError::Database));
    assert_eq!(serde_json::to_string(&e).unwrap(), "\"Database\"");
    assert_eq!(
        serde_json::to_string(&InboxError::MissingMe).unwrap(),
        "\"MissingMe\""
    );
    let sql = DbError::Sqlite(rusqlite::Error::InvalidQuery);
    assert_eq!(InboxError::from(&sql), InboxError::Database);
    assert_eq!(InboxError::from(&DbError::MissingMe), InboxError::MissingMe);
}

/// Env var naming the fake gh dir; set only for the child process.
const FAKE_DIR_VAR: &str = "OCTOLOCO_A58_FAKE_GH_DIR";
const MARK: &str = "--COMMANDS-DONE--";
const CHILD: &str = "commands::inbox::inbox_tests::r4_c2_child_runs_the_commands_under_a_fake_gh";

/// Every argv the fake recorded before and after the child's marker.
fn split_calls(log: &Path) -> (Vec<String>, Vec<String>) {
    let text = std::fs::read_to_string(log).unwrap_or_default();
    let lines: Vec<String> = text.lines().map(String::from).collect();
    match lines.iter().position(|l| l == MARK) {
        Some(i) => (lines[..i].to_vec(), lines[i + 1..].to_vec()),
        None => (lines, Vec::new()),
    }
}

#[test]
fn r4_c2_commands_make_zero_gh_calls_with_a_fake_gh_on_path() {
    let dir = std::env::temp_dir().join(format!("octoloco-a58-fake-gh-{}", std::process::id()));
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
        .env("GH_TOKEN", "gho_fake_token_for_a58")
        .env("GITHUB_TOKEN", "gho_fake_token_for_a58")
        .env("HTTPS_PROXY", proxy)
        .env("HTTP_PROXY", proxy)
        .env("ALL_PROXY", proxy)
        .env(FAKE_DIR_VAR, &dir)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let (during, after) = split_calls(&log);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "child failed or did not run: {stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(during.is_empty(), "inbox commands started gh: {during:?}");
    // Control: the same child, same PATH, does reach the fake once gh is
    // actually started, so zero calls above is not a broken fake.
    assert_eq!(after, ["gh auth status --hostname github.com"], "{after:?}");
}

/// Runs only as the child of the test above (it needs the fake gh env).
#[test]
#[ignore = "child process of r4_c2_commands_make_zero_gh_calls_with_a_fake_gh_on_path"]
fn r4_c2_child_runs_the_commands_under_a_fake_gh() {
    let Some(dir) = std::env::var_os(FAKE_DIR_VAR) else {
        return;
    };
    let log = PathBuf::from(dir).join("calls.log");
    let t = temp_db("child");
    seed(&t.db);
    for b in [
        Bucket::NeedsMe,
        Bucket::Pinned,
        Bucket::Waiting,
        Bucket::Done,
    ] {
        assert_eq!(
            inbox_list_with(&t.db, b, None).unwrap().len(),
            1 + usize::from(b == Bucket::NeedsMe)
        );
    }
    assert_eq!(inbox_counts_with(&t.db).unwrap().needs_me, 2);
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log)
        .unwrap();
    use std::io::Write;
    writeln!(f, "{MARK}").unwrap();
    drop(f);
    // Positive control: actually start gh once through the real runner.
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    use crate::gh::client::{GhClient, RealGhClient};
    let _ = rt.block_on(RealGhClient.auth_status());
}

// --- R4 clause 3 (#58): the inbox commands' IPC types are generated into bindings.ts ---

#[test]
fn r4_c3_inbox_commands_are_registered_and_in_the_committed_bindings() {
    let path = std::env::temp_dir().join(format!(
        "octoloco-a58-inbox-registered-{}.ts",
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
            "inboxList: (bucket: Bucket, repoId: number | null, options?: InvokeOptions) => __TAURI_INVOKE<InboxRow_Serialize[]>(\"inbox_list\"",
            "inboxCounts: (options?: InvokeOptions) => __TAURI_INVOKE<InboxTally>(\"inbox_counts\"",
            "export type InboxRow_Serialize =",
            "export type InboxTally =",
            "export type InboxError =",
            "\"MissingMe\" | ",
            "export type Bucket = \"NeedsMe\" | \"Pinned\" | \"Waiting\" | \"Done\"",
        ] {
            assert!(ts.contains(name), "{name} missing from bindings");
        }
    }
    assert_eq!(fresh, committed, "run UPDATE_BINDINGS=1 cargo test");
}
