//! #58 (I1, I2, R4): the `inbox_list` / `inbox_counts` commands answer from
//! SQLite only, through the inbox module's queries, as the stored viewer;
//! they never start gh (proved by a fake `gh` first on PATH in a child
//! process logging zero calls); errors are codes only; and the commands
//! are in the generated bindings.
//!
//! #67 (I1, U1, R4): rows also carry repo_full_name, ci_state,
//! review_decision, additions and deletions; unknown values cross IPC as
//! null (never "" or 0) and out-of-range counts are a Database code.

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
        // The estimate is added by the command, not the inbox module.
        let got: Vec<InboxRow> = inbox_list_with(&t.db, b, None)
            .unwrap()
            .into_iter()
            .map(|mut r| {
                r.est_min = None;
                r
            })
            .collect();
        assert_eq!(got, want, "{b:?}");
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
    // #67: the enriched fields come back too, still without starting gh.
    enrich(&t.db);
    let rows = inbox_list_with(&t.db, Bucket::NeedsMe, None).unwrap();
    assert_eq!(rows[0].ci_state.as_deref(), Some("FAILURE"));
    assert_eq!(
        rows[0].review_decision.as_deref(),
        Some("CHANGES_REQUESTED")
    );
    assert_eq!((rows[0].additions, rows[0].deletions), (Some(120), Some(7)));
    assert_eq!(rows[0].repo_full_name, "acme/widgets");
    assert_eq!(
        (rows[1].ci_state.as_deref(), rows[1].additions),
        (None, None)
    );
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

/// #67: stores CI, review and size on PR 3 (CI failing, changes requested,
/// +120/-7) and leaves PR 1 with every enriched column NULL.
fn enrich(db: &Db) {
    db.write(|c| {
        c.execute(
            "UPDATE pull_request SET ci_state = 'FAILURE',
             review_decision = 'CHANGES_REQUESTED', additions = 120, deletions = 7
             WHERE node_id = ?1",
            [pr_id(3)],
        )?;
        Ok(())
    })
    .unwrap();
}

fn set_size(db: &Db, n: i64, additions: i64, deletions: i64) {
    db.write(|c| {
        c.execute(
            "UPDATE pull_request SET additions = ?2, deletions = ?3 WHERE node_id = ?1",
            rusqlite::params![pr_id(n), additions, deletions],
        )?;
        Ok(())
    })
    .unwrap();
}

/// An inbox-module row with every enriched field set, for direct mapping.
fn item(additions: Option<i64>, deletions: Option<i64>) -> inbox::InboxItem {
    inbox::InboxItem {
        node_id: pr_id(9),
        repo_id: 7,
        number: 9,
        title: "PR 9".into(),
        url: "https://github.com/acme/widgets/pull/9".into(),
        author_login: Some("alice".into()),
        is_draft: false,
        my_role: "REVIEWER".into(),
        bucket: "NEEDS_ME".into(),
        reason: "REVIEW_REQUESTED".into(),
        urgency: 100,
        is_stale: false,
        pinned: false,
        disposition: "INBOX".into(),
        remote_updated_at: "2026-11-01T10:00:00Z".into(),
        visible: true,
        repo_full_name: "acme/widgets".into(),
        ci_state: Some("PENDING".into()),
        review_decision: Some("APPROVED".into()),
        additions,
        deletions,
    }
}

// --- I1 clause 1 (#67): inbox_list returns repo full name, CI state, review decision, additions and deletions; optional ones optional in the generated TypeScript ---

#[test]
fn i1_c1_inbox_list_maps_enriched_fields_field_for_field() {
    let t = temp_db("enriched");
    seed(&t.db);
    enrich(&t.db);
    // PR 2: review decision only, CI unknown; zero additions, unknown deletions.
    t.db.write(|c| {
        c.execute(
            "UPDATE pull_request SET review_decision = 'REVIEW_REQUIRED', additions = 0
             WHERE node_id = ?1",
            [pr_id(2)],
        )?;
        Ok(())
    })
    .unwrap();
    let needs = inbox_list_with(&t.db, Bucket::NeedsMe, None).unwrap();
    let (three, one) = (&needs[0], &needs[1]);
    assert_eq!(three.node_id, pr_id(3));
    assert_eq!(three.repo_full_name, "acme/widgets");
    assert_eq!(three.ci_state.as_deref(), Some("FAILURE"));
    assert_eq!(three.review_decision.as_deref(), Some("CHANGES_REQUESTED"));
    assert_eq!(three.additions, Some(120));
    assert_eq!(three.deletions, Some(7));
    assert_eq!(one.node_id, pr_id(1));
    assert_eq!(one.repo_full_name, "acme/widgets");
    assert_eq!(
        (one.ci_state.clone(), one.review_decision.clone()),
        (None, None)
    );
    assert_eq!((one.additions, one.deletions), (None, None));
    let two = &inbox_list_with(&t.db, Bucket::Waiting, None).unwrap()[0];
    assert_eq!(two.ci_state, None);
    assert_eq!(two.review_decision.as_deref(), Some("REVIEW_REQUIRED"));
    assert_eq!((two.additions, two.deletions), (Some(0), None));

    // Every field equals the inbox module's row, field for field.
    let src =
        t.db.write(|c| inbox::inbox_list(c, "me", &InboxFilter::bucket(InboxBucket::NeedsMe)))
            .unwrap();
    for (row, i) in needs.iter().zip(&src) {
        assert_eq!(row.repo_full_name, i.repo_full_name);
        assert_eq!(row.ci_state, i.ci_state);
        assert_eq!(row.review_decision, i.review_decision);
        assert_eq!(row.additions.map(i64::from), i.additions);
        assert_eq!(row.deletions.map(i64::from), i.deletions);
    }
}

#[test]
fn i1_c1_try_from_maps_each_enriched_field_to_its_own_slot() {
    let row = InboxRow::try_from(item(Some(11), Some(22))).unwrap();
    assert_eq!(row.repo_full_name, "acme/widgets");
    assert_eq!(row.ci_state.as_deref(), Some("PENDING"));
    assert_eq!(row.review_decision.as_deref(), Some("APPROVED"));
    assert_eq!((row.additions, row.deletions), (Some(11), Some(22)));
    let edge = InboxRow::try_from(item(Some(0), Some(i64::from(u32::MAX)))).unwrap();
    assert_eq!((edge.additions, edge.deletions), (Some(0), Some(u32::MAX)));
    let none = InboxRow::try_from(item(None, None)).unwrap();
    assert_eq!((none.additions, none.deletions), (None, None));
}

#[test]
fn i1_c1_absent_optionals_cross_ipc_as_null_never_empty_or_zero() {
    let t = temp_db("serde");
    seed(&t.db);
    enrich(&t.db);
    let needs = inbox_list_with(&t.db, Bucket::NeedsMe, None).unwrap();
    let set = serde_json::to_value(&needs[0]).unwrap();
    assert_eq!(set["repo_full_name"], serde_json::json!("acme/widgets"));
    assert_eq!(set["ci_state"], serde_json::json!("FAILURE"));
    assert_eq!(
        set["review_decision"],
        serde_json::json!("CHANGES_REQUESTED")
    );
    assert_eq!(set["additions"], serde_json::json!(120));
    assert_eq!(set["deletions"], serde_json::json!(7));
    let unset = serde_json::to_value(&needs[1]).unwrap();
    for k in ["ci_state", "review_decision", "additions", "deletions"] {
        let v = unset.get(k).cloned().unwrap_or(serde_json::Value::Null);
        assert!(v.is_null(), "{k} must be null/absent, got {v}");
        assert_ne!(v, serde_json::json!(""), "{k}");
        assert_ne!(v, serde_json::json!(0), "{k}");
    }
    // Round trip through the JSON text the webview receives: a known zero
    // stays 0 and unknown stays null.
    set_size(&t.db, 1, 0, 0);
    let zero = &inbox_list_with(&t.db, Bucket::NeedsMe, None).unwrap()[1];
    let text = serde_json::to_string(zero).unwrap();
    let back: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(back["additions"], serde_json::json!(0));
    assert_eq!(back["deletions"], serde_json::json!(0));
    assert!(back["ci_state"].is_null() && back["review_decision"].is_null());
}

#[test]
fn i1_c1_out_of_range_additions_or_deletions_are_a_database_code() {
    for (a, d) in [
        (Some(-1), Some(0)),
        (Some(0), Some(-1)),
        (Some(i64::from(u32::MAX) + 1), None),
        (None, Some(i64::from(u32::MAX) + 1)),
        (Some(i64::MIN), None),
        (None, Some(i64::MAX)),
    ] {
        assert_eq!(
            InboxRow::try_from(item(a, d)),
            Err(InboxError::Database),
            "{a:?}/{d:?}"
        );
    }
    // Through the command, from stored values, never truncated or panicking.
    let t = temp_db("range");
    seed(&t.db);
    for (a, d) in [(-5, 1), (1, -5), (i64::from(u32::MAX) + 1, 1), (1, 1 << 40)] {
        set_size(&t.db, 1, a, d);
        assert_eq!(
            inbox_list_with(&t.db, Bucket::NeedsMe, None),
            Err(InboxError::Database),
            "{a}/{d}"
        );
    }
    set_size(&t.db, 1, i64::from(u32::MAX), 0);
    let rows = inbox_list_with(&t.db, Bucket::NeedsMe, None).unwrap();
    assert_eq!(
        (rows[1].additions, rows[1].deletions),
        (Some(u32::MAX), Some(0))
    );
}

#[test]
fn i1_c1_repo_full_name_is_each_prs_own_repo_among_lookalikes() {
    let t = temp_db("lookalike");
    // Names differing by suffix, case, org, a separator and a Cyrillic "і".
    let repos = [
        ("R_kgDOLook1", "widgets", "acme/widgets"),
        ("R_kgDOLook2", "widgets-old", "acme/widgets-old"),
        ("R_kgDOLook3", "Widgets2", "acme/Widgets2"),
        ("R_kgDOLook4", "labs-widgets", "acme-labs/widgets"),
        ("R_kgDOLook5", "w\u{456}dgets", "acme/w\u{456}dgets"),
    ];
    let batch = DiscoveryBatch {
        repos: repos
            .iter()
            .map(|(node, name, full)| RepoRow {
                node_id: (*node).into(),
                name: (*name).into(),
                full_name: (*full).into(),
                default_branch: None,
                is_archived: false,
            })
            .collect(),
        prs: repos
            .iter()
            .enumerate()
            .map(|(k, (node, _, _))| {
                let n = 10 + k as i64;
                let mut p = pr(n, &format!("2026-11-0{}T10:00:00Z", k + 1));
                p.repo_node_id = (*node).into();
                p
            })
            .collect(),
    };
    t.db.upsert_discovery(1, &batch).unwrap();
    t.db.write(|c| {
        for k in 0..repos.len() as i64 {
            c.execute(
                "INSERT INTO pr_derived (pr_id, my_role, bucket, reason, urgency, computed_at)
                 VALUES (?1, 'REVIEWER', 'NEEDS_ME', 'REVIEW_REQUESTED', 100,
                         '2026-11-05T00:00:00Z')",
                [pr_id(10 + k)],
            )?;
        }
        Ok(())
    })
    .unwrap();
    let rows = inbox_list_with(&t.db, Bucket::NeedsMe, None).unwrap();
    assert_eq!(rows.len(), repos.len());
    for (k, (node, _, full)) in repos.iter().enumerate() {
        let row = rows
            .iter()
            .find(|r| r.node_id == pr_id(10 + k as i64))
            .unwrap();
        let want_id: i32 =
            t.db.read(|c| {
                Ok(
                    c.query_row("SELECT id FROM repo WHERE node_id = ?1", [node], |r| {
                        r.get(0)
                    })?,
                )
            })
            .unwrap();
        assert_eq!(row.repo_id, want_id, "{full}");
        assert_eq!(row.repo_full_name, *full, "byte-exact name");
        // Filtering by the repo id returns only that repo's PR and name.
        let only = inbox_list_with(&t.db, Bucket::NeedsMe, Some(want_id)).unwrap();
        assert_eq!(ids(&only), [pr_id(10 + k as i64)]);
        assert_eq!(only[0].repo_full_name, *full);
    }
}

#[test]
fn i1_c1_generated_typescript_has_the_fields_with_optionals_nullable() {
    let path = std::env::temp_dir().join(format!(
        "octoloco-a67-inbox-fields-{}.ts",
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
        let start = ts
            .find("export type InboxRow_Serialize = {")
            .expect("InboxRow_Serialize");
        let body = &ts[start..start + ts[start..].find("};").unwrap()];
        for field in [
            "\trepo_full_name: string,",
            "\tci_state: string | null,",
            "\treview_decision: string | null,",
            "\tadditions: number | null,",
            "\tdeletions: number | null,",
        ] {
            assert!(
                body.contains(field),
                "{field} missing from InboxRow_Serialize"
            );
        }
    }
    assert_eq!(fresh, committed, "run UPDATE_BINDINGS=1 cargo test");
}

// --- R4 clause 2 (#67): generated_bindings_are_up_to_date passes and the commands still make zero gh calls with the new fields (fake gh on PATH) ---
// Covered by r4_c2_commands_make_zero_gh_calls_with_a_fake_gh_on_path, whose
// child (r4_c2_child_runs_the_commands_under_a_fake_gh) now also reads and
// asserts the enriched fields, and by crate::tests::generated_bindings_are_up_to_date.

// --- U11 (#94): rows carry head_sha and last_viewed_sha for "changed since you last looked" ---

#[test]
fn u11_rows_carry_head_sha_and_last_viewed_sha_from_their_tables() {
    let t = temp_db("shas");
    seed(&t.db);
    t.db.write(|c| {
        c.execute(
            "UPDATE pull_request SET head_sha = 'aaaa1111' WHERE node_id = ?1",
            [pr_id(3)],
        )?;
        c.execute(
            "UPDATE pull_request SET head_sha = 'bbbb2222' WHERE node_id = ?1",
            [pr_id(1)],
        )?;
        c.execute(
            "UPDATE pr_local_state SET last_viewed_sha = 'cccc3333' WHERE pr_id = ?1",
            [pr_id(3)],
        )?;
        Ok(())
    })
    .unwrap();
    let needs = inbox_list_with(&t.db, Bucket::NeedsMe, None).unwrap();
    let three = needs.iter().find(|r| r.node_id == pr_id(3)).unwrap();
    assert_eq!(three.head_sha.as_deref(), Some("aaaa1111"));
    assert_eq!(three.last_viewed_sha.as_deref(), Some("cccc3333"));
    // PR 1 has no pr_local_state row: last_viewed_sha is None.
    let one = needs.iter().find(|r| r.node_id == pr_id(1)).unwrap();
    assert_eq!(one.head_sha.as_deref(), Some("bbbb2222"));
    assert_eq!(one.last_viewed_sha, None);
    let n: i64 =
        t.db.read(|c| {
            Ok(c.query_row(
                "SELECT COUNT(*) FROM pr_local_state WHERE pr_id = ?1",
                [pr_id(1)],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(n, 0, "PR 1 must have no local state row");
    let json = serde_json::to_value(one).unwrap();
    assert!(json["last_viewed_sha"].is_null());
    // PR 2 (Waiting): no head sha stored and no local state row.
    let two = &inbox_list_with(&t.db, Bucket::Waiting, None).unwrap()[0];
    assert_eq!(
        (two.head_sha.clone(), two.last_viewed_sha.clone()),
        (None, None)
    );
}

#[test]
fn u11_bindings_expose_head_sha_and_last_viewed_sha() {
    let committed = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(crate::BINDINGS_PATH),
    )
    .expect("read committed bindings");
    let start = committed
        .find("export type InboxRow_Serialize = {")
        .expect("InboxRow_Serialize");
    let body = &committed[start..start + committed[start..].find("};").unwrap()];
    for field in [
        "\thead_sha: string | null,",
        "\tlast_viewed_sha: string | null,",
    ] {
        assert!(
            body.contains(field),
            "{field} missing from InboxRow_Serialize"
        );
    }
}

// --- #245: rows carry new_events_since_viewed ---

fn seed_viewed_with_events(t: &TempDb, viewed_at: &str) {
    seed(&t.db);
    t.db.write(|c| {
        c.execute(
            "UPDATE pr_local_state SET last_viewed_at = ?2 WHERE pr_id = ?1",
            rusqlite::params![pr_id(3), viewed_at],
        )?;
        for (i, ts) in [
            "2026-01-01T09:00:00Z",
            "2026-01-01T11:00:00Z",
            "2026-01-01T12:00:00Z",
            "2026-01-01T13:00:00Z",
        ]
        .iter()
        .enumerate()
        {
            c.execute(
                "INSERT INTO pr_event (id, pr_id, kind, occurred_at) VALUES (?1, ?2, 'COMMENT', ?3)",
                rusqlite::params![format!("ev{i}"), pr_id(3), ts],
            )?;
        }
        Ok(())
    })
    .unwrap();
}

fn new_events_of(t: &TempDb, n: i64) -> Option<u32> {
    let needs = inbox_list_with(&t.db, Bucket::NeedsMe, None).unwrap();
    needs
        .iter()
        .find(|r| r.node_id == pr_id(n))
        .unwrap()
        .new_events_since_viewed
}

#[test]
fn new_events_since_viewed_is_none_for_never_viewed() {
    let t = temp_db("new_events_none");
    seed_viewed_with_events(&t, "2026-01-01T10:00:00Z");
    // PR 1 has no local state row: never viewed.
    assert_eq!(new_events_of(&t, 1), None);
}

#[test]
fn new_events_since_viewed_counts_three_later_events() {
    let t = temp_db("new_events_three");
    seed_viewed_with_events(&t, "2026-01-01T10:00:00Z");
    assert_eq!(new_events_of(&t, 3), Some(3));
}

#[test]
fn new_events_since_viewed_is_zero_when_nothing_newer() {
    let t = temp_db("new_events_zero");
    seed_viewed_with_events(&t, "2026-01-02T00:00:00Z");
    assert_eq!(new_events_of(&t, 3), Some(0));
}

// --- #252: rows carry the PR's labels ---

fn labels_of(t: &TempDb, n: i64) -> Vec<String> {
    let needs = inbox_list_with(&t.db, Bucket::NeedsMe, None).unwrap();
    needs
        .iter()
        .find(|r| r.node_id == pr_id(n))
        .unwrap()
        .labels
        .clone()
}

#[test]
fn inbox_row_labels_lists_the_labels_of_a_pr_with_two() {
    let t = temp_db("row_labels_two");
    seed(&t.db);
    t.db.write(|c| {
        let repo_id: i64 = c.query_row(
            "SELECT repo_id FROM pull_request WHERE node_id = ?1",
            [pr_id(1)],
            |r| r.get(0),
        )?;
        for name in ["bug", "area/api"] {
            c.execute(
                "INSERT INTO label (repo_id, name, color) VALUES (?1, ?2, 'ff0000')",
                rusqlite::params![repo_id, name],
            )?;
            c.execute(
                "INSERT INTO pr_label (pr_id, label_id)
                 SELECT ?1, id FROM label WHERE repo_id = ?2 AND name = ?3",
                rusqlite::params![pr_id(1), repo_id, name],
            )?;
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(labels_of(&t, 1), ["area/api", "bug"]);
}

#[test]
fn inbox_row_labels_is_empty_for_a_pr_with_none() {
    let t = temp_db("row_labels_none");
    seed(&t.db);
    assert!(labels_of(&t, 1).is_empty());
}
