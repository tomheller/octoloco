//! #106: `mark_done`, `snooze`, `pin`, `unpin` and `undo` call the inbox
//! disposition functions and return the prior-state snapshot; all five are
//! registered and in the committed bindings; a bad pr id or time is a
//! typed error that does not echo the value and writes nothing.

use super::*;
use crate::db::discovery::{DiscoveryBatch, PrRow, RepoRow};
use std::path::PathBuf;

const REPO: &str = "R_kgDODispCmd";
const PR: &str = "PR_kwDODispCmd0001";
const T_NOW: &str = "2026-11-20T12:00:00Z";
const T_UNTIL: &str = "2026-11-21T09:00:00Z";
/// The latest of the PR's events, inserted out of order.
const T_LATEST: &str = "2026-11-19T08:30:00Z";

struct TempDb {
    db: Db,
    dir: PathBuf,
}

impl Drop for TempDb {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A file-backed Db with one stored PR carrying three events.
fn temp_db(tag: &str) -> TempDb {
    let dir = std::env::temp_dir().join(format!("octoloco-a106-{tag}-{}", std::process::id()));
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
            prs: vec![PrRow {
                node_id: PR.into(),
                repo_node_id: REPO.into(),
                number: 1,
                title: "PR 1".into(),
                body: None,
                url: "https://github.com/acme/widgets/pull/1".into(),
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
                created_at: "2026-11-01T00:00:00Z".into(),
                remote_updated_at: "2026-11-19T09:00:00Z".into(),
                closed_at: None,
                merged_at: None,
                participants: vec![],
                labels: vec![],
            }],
        },
    )
    .unwrap();
    db.write(|c| {
        for (id, at) in [
            ("EV_b", T_LATEST),
            ("EV_a", "2026-11-02T00:00:00Z"),
            ("EV_c", "2026-11-10T00:00:00Z"),
        ] {
            c.execute(
                "INSERT INTO pr_event (id, pr_id, kind, actor_login, actor_is_bot, occurred_at)
                 VALUES (?1, ?2, 'COMMENT', 'bob', 0, ?3)",
                rusqlite::params![id, PR, at],
            )?;
        }
        Ok(())
    })
    .unwrap();
    TempDb { db, dir }
}

/// The PR's stored local state, as a token, or `None` without a row.
fn stored(db: &Db) -> Option<UndoToken> {
    use rusqlite::OptionalExtension;
    db.read(|c| {
        Ok(c.query_row(
            "SELECT disposition, pinned, done_at, snoozed_until, handled_until
             FROM pr_local_state WHERE pr_id = ?1",
            [PR],
            |r| {
                Ok(UndoToken {
                    pr_id: PR.into(),
                    disposition: r.get(0)?,
                    pinned: r.get(1)?,
                    done_at: r.get(2)?,
                    snoozed_until: r.get(3)?,
                    handled_until: r.get(4)?,
                })
            },
        )
        .optional()?)
    })
    .unwrap()
}

fn token(
    disposition: &str,
    pinned: bool,
    done_at: Option<&str>,
    snoozed_until: Option<&str>,
    handled_until: Option<&str>,
) -> UndoToken {
    UndoToken {
        pr_id: PR.into(),
        disposition: disposition.into(),
        pinned,
        done_at: done_at.map(String::from),
        snoozed_until: snoozed_until.map(String::from),
        handled_until: handled_until.map(String::from),
    }
}

fn fresh() -> UndoToken {
    token("INBOX", false, None, None, None)
}

// --- clause 1: each command calls the inbox function and returns the prior-state snapshot ---

#[test]
fn mark_done_returns_the_prior_state_and_marks_done_through_events() {
    let t = temp_db("done");
    let undo = mark_done_at(&t.db, PR, T_NOW).unwrap();
    assert_eq!(undo, fresh(), "prior state of a PR with no row");
    // handled_until is the PR's latest event, as the inbox function sets it.
    assert_eq!(
        stored(&t.db),
        Some(token("DONE", false, Some(T_NOW), None, Some(T_LATEST)))
    );
    // A second mark_done returns the DONE state it replaces.
    let again = mark_done_at(&t.db, PR, "2026-11-20T13:00:00Z").unwrap();
    assert_eq!(
        again,
        token("DONE", false, Some(T_NOW), None, Some(T_LATEST))
    );
}

#[test]
fn mark_done_uses_the_current_time() {
    let t = temp_db("now");
    let before = now_iso();
    mark_done_with(&t.db, PR).unwrap();
    let after = now_iso();
    let done_at = stored(&t.db).unwrap().done_at.unwrap();
    assert!(
        before <= done_at && done_at <= after,
        "{before} {done_at} {after}"
    );
}

#[test]
fn snooze_pin_and_unpin_return_the_prior_state() {
    let t = temp_db("actions");
    mark_done_at(&t.db, PR, T_NOW).unwrap();
    let done = token("DONE", false, Some(T_NOW), None, Some(T_LATEST));

    assert_eq!(snooze_with(&t.db, PR, T_UNTIL).unwrap(), done);
    let snoozed = token("SNOOZED", false, Some(T_NOW), Some(T_UNTIL), Some(T_LATEST));
    assert_eq!(stored(&t.db), Some(snoozed.clone()));

    assert_eq!(pin_with(&t.db, PR).unwrap(), snoozed);
    let pinned = UndoToken {
        pinned: true,
        ..snoozed.clone()
    };
    assert_eq!(stored(&t.db), Some(pinned.clone()));

    assert_eq!(unpin_with(&t.db, PR).unwrap(), pinned);
    assert_eq!(stored(&t.db), Some(snoozed));
}

#[test]
fn undo_takes_the_token_back_in_and_returns_the_redo_token() {
    let t = temp_db("undo");
    pin_with(&t.db, PR).unwrap();
    let before_snooze = token("INBOX", true, None, None, None);
    let undo_snooze = snooze_with(&t.db, PR, T_UNTIL).unwrap();
    assert_eq!(undo_snooze, before_snooze);

    // As the webview sends it: JSON out, JSON back in.
    let wire: UndoToken =
        serde_json::from_str(&serde_json::to_string(&undo_snooze).unwrap()).unwrap();
    let redo = undo_with(&t.db, wire).unwrap();
    assert_eq!(stored(&t.db), Some(before_snooze));
    assert_eq!(
        redo,
        token("SNOOZED", true, None, Some(T_UNTIL), Some(T_LATEST)),
        "undo returns the state it replaced"
    );
    // Undoing the undo redoes the snooze.
    assert_eq!(
        undo_with(&t.db, redo.clone()).unwrap(),
        token("INBOX", true, None, None, None)
    );
    assert_eq!(stored(&t.db), Some(redo));
}

// --- clause 3: a bad pr id or time is a typed error that does not echo the value ---

#[test]
fn a_bad_pr_id_or_time_is_a_code_that_does_not_echo_and_writes_nothing() {
    let t = temp_db("bad");
    let bad_id = "not a node id SECRETVALUE";
    let bad_time = "tomorrow SECRETVALUE";
    let cases: Vec<(&str, Result<UndoToken, DispositionError>, DispositionError)> = vec![
        (
            "mark_done id",
            mark_done_with(&t.db, bad_id),
            DispositionError::BadPrId,
        ),
        (
            "mark_done time",
            mark_done_at(&t.db, PR, bad_time),
            DispositionError::BadTime,
        ),
        (
            "snooze id",
            snooze_with(&t.db, bad_id, T_UNTIL),
            DispositionError::BadPrId,
        ),
        (
            "snooze time",
            snooze_with(&t.db, PR, bad_time),
            DispositionError::BadTime,
        ),
        (
            "snooze empty",
            snooze_with(&t.db, PR, ""),
            DispositionError::BadTime,
        ),
        ("pin id", pin_with(&t.db, bad_id), DispositionError::BadPrId),
        ("unpin id", unpin_with(&t.db, ""), DispositionError::BadPrId),
        (
            "undo id",
            undo_with(
                &t.db,
                UndoToken {
                    pr_id: bad_id.into(),
                    ..fresh()
                },
            ),
            DispositionError::BadPrId,
        ),
        (
            "undo time",
            undo_with(
                &t.db,
                UndoToken {
                    snoozed_until: Some(bad_time.into()),
                    ..fresh()
                },
            ),
            DispositionError::BadTime,
        ),
        (
            "undo disposition",
            undo_with(
                &t.db,
                UndoToken {
                    disposition: "SECRETVALUE".into(),
                    ..fresh()
                },
            ),
            DispositionError::BadSnapshot,
        ),
    ];
    for (what, got, want) in cases {
        assert_eq!(got, Err(want), "{what}");
        let wire = serde_json::to_string(&want).unwrap();
        assert!(!wire.contains("SECRETVALUE") && !format!("{want:?}").contains("SECRETVALUE"));
    }
    assert_eq!(
        serde_json::to_string(&DispositionError::BadPrId).unwrap(),
        "\"BadPrId\""
    );
    assert_eq!(
        serde_json::to_string(&DispositionError::BadTime).unwrap(),
        "\"BadTime\""
    );
    // Nothing was written by any refused call.
    assert_eq!(stored(&t.db), None);
    let rows: i64 =
        t.db.read(|c| Ok(c.query_row("SELECT COUNT(*) FROM pr_local_state", [], |r| r.get(0))?))
            .unwrap();
    assert_eq!(rows, 0);
}

// --- clause 2: all five registered in lib.rs and present in the committed bindings ---

#[test]
fn all_five_commands_are_registered_and_in_the_committed_bindings() {
    let path = std::env::temp_dir().join(format!(
        "octoloco-a106-registered-{}.ts",
        std::process::id()
    ));
    crate::ipc_builder()
        .export(specta_typescript::Typescript::default(), &path)
        .expect("export");
    let fresh_ts = std::fs::read_to_string(&path).expect("read");
    let _ = std::fs::remove_file(&path);
    let committed = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(crate::BINDINGS_PATH),
    )
    .expect("read committed bindings");
    for ts in [&fresh_ts, &committed] {
        for needle in [
            "markDone: (prId: string, options?: InvokeOptions) => __TAURI_INVOKE<UndoToken_Serialize>(\"mark_done\"",
            "snooze: (prId: string, until: string, options?: InvokeOptions) => __TAURI_INVOKE<UndoToken_Serialize>(\"snooze\"",
            "pin: (prId: string, options?: InvokeOptions) => __TAURI_INVOKE<UndoToken_Serialize>(\"pin\"",
            "unpin: (prId: string, options?: InvokeOptions) => __TAURI_INVOKE<UndoToken_Serialize>(\"unpin\"",
            "undo: (token: UndoToken_Deserialize, options?: InvokeOptions) => __TAURI_INVOKE<UndoToken_Serialize>(\"undo\"",
            "export type UndoToken = UndoToken_Serialize | UndoToken_Deserialize;",
            "export type DispositionError =",
        ] {
            assert!(ts.contains(needle), "{needle} missing from bindings");
        }
    }
    assert_eq!(fresh_ts, committed, "run UPDATE_BINDINGS=1 cargo test");
}

/// U57: a snooze can be ended at once, and that can be undone.
#[test]
fn u57_unsnooze_brings_it_back_and_undo_snoozes_it_again() {
    let t = temp_db("unsnooze");
    snooze_with(&t.db, PR, T_UNTIL).unwrap();
    let before = unsnooze_with(&t.db, PR).unwrap();
    assert_eq!(before.disposition, "SNOOZED");
    assert_eq!(stored(&t.db).unwrap().disposition, "INBOX");
    assert_eq!(stored(&t.db).unwrap().snoozed_until, None);
    undo_with(&t.db, before).unwrap();
    assert_eq!(
        stored(&t.db).unwrap().snoozed_until.as_deref(),
        Some(T_UNTIL)
    );
}
