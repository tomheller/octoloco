//! D1: a re-sync never alters pr_local_state; v_inbox binds `me` and mutes bots.

use super::*;

fn seed(conn: &Connection) {
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'alice');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'r', 'acme/r');
         INSERT INTO pull_request (node_id, repo_id, number, title, url, state, created_at,
             remote_updated_at, summary_fetched_at)
           VALUES ('PR1', 1, 1, 'old', 'u', 'OPEN', 't', 't', 't');
         INSERT INTO pr_derived (pr_id, my_role, bucket, reason, computed_at)
           VALUES ('PR1', 'REVIEWER', 'NEEDS_ME', 'REVIEW_REQUESTED', 't');
         INSERT INTO pr_local_state (pr_id, disposition, pinned, done_at, handled_until, note)
           VALUES ('PR1', 'DONE', 1, '2026-01-01T00:00:00Z', '2026-01-02T00:00:00Z', 'keep me');",
    )
    .unwrap();
}

/// Simulates a re-sync: remote rows are replaced wholesale.
fn resync(conn: &Connection) {
    conn.execute_batch(
        "DELETE FROM pull_request;
         INSERT INTO pull_request (node_id, repo_id, number, title, url, state, created_at,
             remote_updated_at, summary_fetched_at)
           VALUES ('PR1', 1, 1, 'new title', 'u', 'OPEN', 't', 't2', 't2');",
    )
    .unwrap();
}

type LocalRow = (String, i64, Option<String>, Option<String>, Option<String>);

fn local_row(conn: &Connection) -> LocalRow {
    conn.query_row(
        "SELECT disposition, pinned, done_at, handled_until, note FROM pr_local_state",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )
    .unwrap()
}

#[test]
fn resync_leaves_local_state_untouched() {
    let conn = open_in_memory().unwrap();
    seed(&conn);
    let before = local_row(&conn);
    resync(&conn);
    resync(&conn);
    assert_eq!(local_row(&conn), before);
    let title: String = conn
        .query_row("SELECT title FROM pull_request", [], |r| r.get(0))
        .unwrap();
    assert_eq!(title, "new title");
}

fn add_event(conn: &Connection, id: &str, actor: &str, is_bot: i64) {
    conn.execute(
        "INSERT INTO pr_event (id, pr_id, kind, actor_login, actor_is_bot, occurred_at)
         VALUES (?1, 'PR1', 'COMMENT', ?2, ?3, '2026-02-01T00:00:00Z')",
        rusqlite::params![id, actor, is_bot],
    )
    .unwrap();
}

fn set_muted(conn: &Connection, json: &str) {
    conn.execute(
        "INSERT INTO setting (key, value) VALUES ('muted_bots', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [json],
    )
    .unwrap();
}

struct Case {
    name: &'static str,
    actor: &'static str,
    is_bot: i64,
    muted: &'static str,
    me: &'static str,
    visible: bool,
}

#[test]
fn done_pr_resurfaces_by_me_and_muted_bots_table() {
    let cases = [
        Case {
            name: "other human resurfaces",
            actor: "bob",
            is_bot: 0,
            muted: "[]",
            me: "alice",
            visible: true,
        },
        Case {
            name: "my own activity does not",
            actor: "alice",
            is_bot: 0,
            muted: "[]",
            me: "alice",
            visible: false,
        },
        Case {
            name: "same actor resurfaces when me differs",
            actor: "alice",
            is_bot: 0,
            muted: "[]",
            me: "bob",
            visible: true,
        },
        Case {
            name: "unmuted bot resurfaces",
            actor: "ci-bot",
            is_bot: 1,
            muted: "[]",
            me: "alice",
            visible: true,
        },
        Case {
            name: "muted bot excluded",
            actor: "ci-bot",
            is_bot: 1,
            muted: "[\"ci-bot\"]",
            me: "alice",
            visible: false,
        },
        Case {
            name: "other bot still resurfaces",
            actor: "dep-bot",
            is_bot: 1,
            muted: "[\"ci-bot\"]",
            me: "alice",
            visible: true,
        },
    ];
    for c in cases {
        let mut conn = open_in_memory().unwrap();
        seed(&conn);
        set_muted(&conn, c.muted);
        add_event(&conn, "E1", c.actor, c.is_bot);
        let ids = inbox_ids_on_writer(&mut conn, c.me).unwrap();
        assert_eq!(ids.contains(&"PR1".to_string()), c.visible, "{}", c.name);
    }
}

#[test]
fn me_is_rebound_per_call() {
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    add_event(&conn, "E1", "bob", 0);
    assert_eq!(inbox_ids_on_writer(&mut conn, "alice").unwrap().len(), 1);
    assert!(inbox_ids_on_writer(&mut conn, "bob").unwrap().is_empty());
}

#[test]
fn no_me_row_means_nothing_resurfaces() {
    let conn = open_in_memory().unwrap();
    seed(&conn);
    add_event(&conn, "E1", "bob", 0);
    let n: i64 = conn
        .query_row("SELECT count(*) FROM v_inbox", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
}

#[test]
fn empty_me_is_refused() {
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    for me in ["", "  "] {
        assert!(matches!(
            inbox_ids_on_writer(&mut conn, me),
            Err(DbError::MissingMe)
        ));
    }
}

fn temp_db(tag: &str) -> (Db, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("octoloco-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("t.db")).unwrap();
    (db, dir)
}

/// PR1 resurfaces for alice (bob commented); PR2 resurfaces for bob (alice commented).
fn seed_two(conn: &Connection) {
    seed(conn);
    conn.execute_batch(
        "INSERT INTO pull_request (node_id, repo_id, number, title, url, state, created_at,
             remote_updated_at, summary_fetched_at)
           VALUES ('PR2', 1, 2, 't2', 'u', 'OPEN', 't', 't', 't');
         INSERT INTO pr_derived (pr_id, my_role, bucket, reason, computed_at)
           VALUES ('PR2', 'REVIEWER', 'NEEDS_ME', 'REVIEW_REQUESTED', 't');
         INSERT INTO pr_local_state (pr_id, disposition, handled_until)
           VALUES ('PR2', 'DONE', '2026-01-02T00:00:00Z');
         INSERT INTO pr_event (id, pr_id, kind, actor_login, occurred_at)
           VALUES ('E2', 'PR2', 'COMMENT', 'alice', '2026-02-01T00:00:00Z');",
    )
    .unwrap();
    add_event(conn, "E1", "bob", 0);
}

#[test]
fn writing_me_on_a_reader_fails_and_leaves_me_unchanged() {
    let (db, dir) = temp_db("ro");
    db.write(|c| {
        seed_two(c);
        set_me(c, "carol")
    })
    .unwrap();
    let r = db.read(|c| set_me(c, "mallory"));
    assert!(r.is_err(), "reader accepted a write");
    let me: String = db
        .read(|c| Ok(c.query_row("SELECT login FROM me", [], |r| r.get(0))?))
        .unwrap();
    assert_eq!(me, "carol");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn inbox_ids_works_while_a_reader_is_open() {
    let (db, dir) = temp_db("open");
    db.write(|c| {
        seed_two(c);
        Ok(())
    })
    .unwrap();
    db.read(|_reader| {
        assert_eq!(db.inbox_ids("alice").unwrap(), vec!["PR1".to_string()]);
        assert_eq!(db.inbox_ids("bob").unwrap(), vec!["PR2".to_string()]);
        Ok(())
    })
    .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn concurrent_callers_each_get_their_own_me() {
    let (db, dir) = temp_db("race");
    db.write(|c| {
        seed_two(c);
        Ok(())
    })
    .unwrap();
    let db = std::sync::Arc::new(db);
    let handles: Vec<_> = [("alice", "PR1"), ("bob", "PR2")]
        .into_iter()
        .map(|(me, want)| {
            let db = std::sync::Arc::clone(&db);
            std::thread::spawn(move || {
                for _ in 0..200 {
                    assert_eq!(db.inbox_ids(me).unwrap(), vec![want.to_string()], "{me}");
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn migration_comment_no_longer_claims_schema_sql() {
    let src = include_str!("mod.rs");
    assert!(!src.contains("minus its PRAGMAs"));
}

mod discovery_resync {
    //! D1 through the real discovery writer: remote changes never reach pr_local_state.

    use super::super::discovery::{
        DiscoveryBatch, LabelRow, ParticipantRow, PrRow, RepoRow, UserRole, upsert_discovery,
    };
    use super::*;

    fn pr(node: &str, number: i64, title: &str, sha: &str, state: &str) -> PrRow {
        PrRow {
            node_id: node.into(),
            repo_node_id: "R1".into(),
            number,
            title: title.into(),
            body: None,
            url: "u".into(),
            author_login: Some("bob".into()),
            state: state.into(),
            is_draft: false,
            head_ref: None,
            head_sha: Some(sha.into()),
            base_ref: None,
            review_decision: None,
            mergeable: None,
            merge_state_status: None,
            ci_state: None,
            additions: None,
            deletions: None,
            changed_files: None,
            created_at: "2026-01-01T00:00:00Z".into(),
            remote_updated_at: format!("2026-02-0{number}T00:00:00Z"),
            closed_at: None,
            merged_at: None,
            participants: vec![
                ParticipantRow::User {
                    login: "bob".into(),
                    role: UserRole::Author,
                },
                ParticipantRow::TeamReviewRequest {
                    org: "acme".into(),
                    slug: "core".into(),
                },
            ],
            labels: vec![LabelRow {
                name: "bug".into(),
                color: None,
            }],
        }
    }

    fn batch(title: &str, sha: &str, state: &str) -> DiscoveryBatch {
        DiscoveryBatch {
            repos: vec![RepoRow {
                node_id: "R1".into(),
                name: "r".into(),
                full_name: "acme/r".into(),
                default_branch: None,
                is_archived: false,
            }],
            prs: vec![
                pr("PR1", 1, title, sha, state),
                pr("PR2", 2, title, sha, "OPEN"),
            ],
        }
    }

    type FullRow = Vec<(
        String,
        String,
        i64,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    )>;

    fn dump(conn: &Connection) -> FullRow {
        conn.prepare(
            "SELECT pr_id, disposition, pinned, done_at, snoozed_until, handled_until,
                    last_viewed_at, last_viewed_sha, note
             FROM pr_local_state ORDER BY pr_id",
        )
        .unwrap()
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
                r.get(8)?,
            ))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect()
    }

    // --- D1 clause 2: a re-sync never alters pr_local_state ---
    /// #17 clause 2: a re-sync never alters pr_local_state.
    #[test]
    fn clause_2_discovery_resync_never_alters_local_state() {
        let conn = open_in_memory().unwrap();
        conn.execute_batch(
            "INSERT INTO account (id, login) VALUES (1, 'alice');
             INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');",
        )
        .unwrap();
        upsert_discovery(&conn, 1, &batch("old", "aaa", "OPEN"), "t1").unwrap();
        // Local state for PR1 (every column set) and for a PR discovery has never seen.
        conn.execute_batch(
            "INSERT INTO pr_local_state VALUES ('PR1', 'SNOOZED', 1, '2026-01-01T00:00:00Z',
               '2026-09-01T00:00:00Z', '2026-01-02T00:00:00Z', '2026-01-03T00:00:00Z', 'aaa', 'keep me');
             INSERT INTO pr_local_state (pr_id, disposition, note) VALUES ('GONE', 'DONE', 'orphan');",
        )
        .unwrap();
        let before = dump(&conn);
        assert_eq!(before.len(), 2);
        // PR1 changes remotely: new title, force-push, merged; PR2 has no local row.
        let evil = "x'); UPDATE pr_local_state SET note = 'pwned'; --";
        for (i, b) in [
            batch("new title", "bbb", "OPEN"),
            batch(evil, "ccc", "MERGED"),
            batch(evil, "ccc", "MERGED"),
            batch("back", "aaa", "CLOSED"),
        ]
        .iter()
        .enumerate()
        {
            upsert_discovery(&conn, 1, b, &format!("t{}", i + 2)).unwrap();
            assert_eq!(dump(&conn), before, "after resync {i}");
        }
        // A failing batch rolls back and still leaves local state alone.
        let mut bad = batch("x", "d", "OPEN");
        bad.prs[1].participants.push(ParticipantRow::User {
            login: "a/b".into(),
            role: UserRole::Author,
        });
        assert!(upsert_discovery(&conn, 1, &bad, "t9").is_err());
        assert_eq!(dump(&conn), before);
        let (title, sha): (String, String) = conn
            .query_row(
                "SELECT title, head_sha FROM pull_request WHERE node_id = 'PR1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((title.as_str(), sha.as_str()), ("back", "aaa"));
    }
}

// --- D1 clause 3 (#44): pr_local_state is untouched and a failing batch rolls back everything ---

mod detail_sync_44 {
    use super::*;
    use crate::db::detail::{
        CheckRunRow, CommentRow, DetailBatch, EventRow, PrDetail, ReviewRow, store_detail,
        store_detail_then,
    };
    use rusqlite::types::Value;

    const T0: &str = "2026-05-01T00:00:00Z";
    const T1: &str = "2026-05-02T00:00:00Z";
    const SHA: &str = "cccccccccccccccccccccccccccccccccccccccc";

    fn seed2(conn: &Connection) {
        seed(conn);
        conn.execute_batch(
            "INSERT INTO pull_request (node_id, repo_id, number, title, url, state, created_at,
                 remote_updated_at, summary_fetched_at)
               VALUES ('PR2', 1, 2, 'two', 'u', 'OPEN', 't', 't', 't');
             INSERT INTO pr_local_state (pr_id, disposition, snoozed_until, last_viewed_sha)
               VALUES ('PR2', 'SNOOZED', '2027-01-01T00:00:00Z', 'abc');",
        )
        .unwrap();
    }

    fn detail(pr: &str, n: usize) -> PrDetail {
        let id = |s: &str, i: usize| format!("{pr}-{s}{i}");
        PrDetail {
            pr_node_id: pr.into(),
            reviews: (0..n)
                .map(|i| ReviewRow {
                    id: id("RV", i),
                    author_login: Some("bob".into()),
                    state: "COMMENTED".into(),
                    commit_sha: Some(SHA.into()),
                    submitted_at: Some("2026-04-01T00:00:00Z".into()),
                })
                .collect(),
            threads: Vec::new(),
            comments: (0..n)
                .map(|i| CommentRow {
                    id: id("C", i),
                    author_login: Some("bob".into()),
                    body: Some("hi".into()),
                    url: None,
                    created_at: "2026-04-01T00:00:00Z".into(),
                })
                .collect(),
            check_runs: (0..n)
                .map(|i| CheckRunRow {
                    id: id("CR", i),
                    head_sha: SHA.into(),
                    name: "build".into(),
                    status: Some("COMPLETED".into()),
                    conclusion: Some("SUCCESS".into()),
                    is_required: None,
                    details_url: None,
                    completed_at: None,
                })
                .collect(),
            events: (0..n)
                .map(|i| EventRow {
                    id: id("E", i),
                    kind: "COMMENT".into(),
                    actor_login: Some("bob".into()),
                    actor_is_bot: false,
                    occurred_at: "2026-04-01T00:00:00Z".into(),
                    head_sha: None,
                    payload: None,
                })
                .collect(),
        }
    }

    fn all_local(conn: &Connection) -> Vec<Vec<Value>> {
        let mut st = conn
            .prepare("SELECT rowid, * FROM pr_local_state ORDER BY rowid")
            .unwrap();
        let n = st.column_count();
        st.query_map([], |r| (0..n).map(|i| r.get::<_, Value>(i)).collect())
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    /// Every row of every table the writer or its hook can touch.
    fn everything(conn: &Connection) -> Vec<(String, Vec<Value>)> {
        let mut out = Vec::new();
        for t in [
            "pull_request",
            "review",
            "review_thread",
            "comment",
            "check_run",
            "pr_event",
            "pr_derived",
            "pr_local_state",
        ] {
            let mut st = conn
                .prepare(&format!("SELECT rowid, * FROM {t} ORDER BY rowid"))
                .unwrap();
            let n = st.column_count();
            let rows: Vec<Vec<Value>> = st
                .query_map([], |r| (0..n).map(|i| r.get::<_, Value>(i)).collect())
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            out.extend(rows.into_iter().map(|r| (t.to_string(), r)));
        }
        out
    }

    fn count(conn: &Connection, table: &str) -> i64 {
        conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn clause3_detail_sync_leaves_pr_local_state_untouched() {
        let conn = open_in_memory().unwrap();
        seed2(&conn);
        let before = all_local(&conn);
        assert_eq!(before.len(), 2);
        let b = DetailBatch {
            prs: vec![detail("PR1", 3), detail("PR2", 2)],
        };
        store_detail(&conn, &b, T0).unwrap();
        store_detail(&conn, &b, T1).unwrap();
        // A shrinking re-sync deletes remote children, never local state.
        let shrink = DetailBatch {
            prs: vec![detail("PR1", 0), detail("PR2", 1)],
        };
        store_detail(&conn, &shrink, T1).unwrap();
        assert_eq!(all_local(&conn), before);
        assert_eq!(count(&conn, "review"), 1);
        // Detail for a PR with no local row does not create one.
        conn.execute("DELETE FROM pr_local_state WHERE pr_id = 'PR2'", [])
            .unwrap();
        let after_delete = all_local(&conn);
        store_detail(&conn, &b, T1).unwrap();
        assert_eq!(all_local(&conn), after_delete);
    }

    #[test]
    fn clause3_failure_in_after_hook_rolls_back_the_whole_batch() {
        let conn = open_in_memory().unwrap();
        seed2(&conn);
        store_detail(
            &conn,
            &DetailBatch {
                prs: vec![detail("PR1", 2)],
            },
            T0,
        )
        .unwrap();
        let before = everything(&conn);
        let b = DetailBatch {
            prs: vec![detail("PR1", 0), detail("PR2", 3)],
        };
        let mut seen_mid = 0;
        let err = store_detail_then(&conn, &b, T1, |tx, ids| {
            // Mid-transaction: the batch's writes are visible here...
            assert_eq!(ids, ["PR1", "PR2"]);
            seen_mid = tx
                .query_row("SELECT count(*) FROM review WHERE pr_id = 'PR2'", [], |r| {
                    r.get(0)
                })
                .unwrap();
            tx.execute("DELETE FROM pr_derived", []).unwrap();
            // ...then the step that recomputes pr_derived fails.
            Err(DbError::Poisoned)
        })
        .unwrap_err();
        assert!(matches!(err, DbError::Poisoned), "{err:?}");
        assert_eq!(seen_mid, 3);
        assert_eq!(everything(&conn), before, "nothing partial persists");
    }

    #[test]
    fn clause3_sql_failure_mid_batch_rolls_back_everything() {
        let conn = open_in_memory().unwrap();
        seed2(&conn);
        store_detail(
            &conn,
            &DetailBatch {
                prs: vec![detail("PR1", 2)],
            },
            T0,
        )
        .unwrap();
        let before = everything(&conn);
        // Force SQLite to fail on PR2's last check run, after PR1's deletes
        // and PR2's reviews and comments are already written.
        conn.execute_batch(
            "CREATE TEMP TRIGGER fail_44 BEFORE INSERT ON check_run
             WHEN NEW.id = 'PR2-CR2'
             BEGIN SELECT RAISE(ABORT, 'forced failure #44'); END;",
        )
        .unwrap();
        let b = DetailBatch {
            prs: vec![detail("PR1", 0), detail("PR2", 3)],
        };
        let err = store_detail(&conn, &b, T1).unwrap_err();
        assert!(err.to_string().contains("forced failure #44"), "{err}");
        assert_eq!(everything(&conn), before, "nothing partial persists");
        // The same batch commits once the fault is gone.
        conn.execute_batch("DROP TRIGGER fail_44;").unwrap();
        store_detail(&conn, &b, T1).unwrap();
        assert_eq!(count(&conn, "check_run"), 3);
        assert_eq!(
            all_local(&conn),
            before
                .iter()
                .filter(|(t, _)| t == "pr_local_state")
                .map(|(_, r)| r.clone())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn clause3_pr_derived_recompute_commits_with_the_batch() {
        let conn = open_in_memory().unwrap();
        seed2(&conn);
        let local = all_local(&conn);
        store_detail_then(
            &conn,
            &DetailBatch {
                prs: vec![detail("PR1", 1), detail("PR2", 1)],
            },
            T0,
            |tx, ids| {
                for id in ids {
                    tx.execute(
                        "INSERT INTO pr_derived (pr_id, my_role, bucket, reason, computed_at)
                         VALUES (?1, 'AUTHOR', 'WAITING', 'AWAITING_REVIEWERS', ?2)
                         ON CONFLICT(pr_id) DO UPDATE SET computed_at = excluded.computed_at",
                        rusqlite::params![id, T0],
                    )?;
                }
                Ok(())
            },
        )
        .unwrap();
        let n: i64 = conn
            .query_row(
                "SELECT count(*) FROM pr_derived WHERE computed_at = ?1",
                [T0],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 2);
        assert_eq!(all_local(&conn), local);
    }
}
