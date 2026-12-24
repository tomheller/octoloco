//! S12, S14 (#44): detail sync stores reviews, threads, comments, check
//! runs and `pr_event` rows per PR, replacing them atomically.

use super::*;
use crate::db::open_in_memory;
use rusqlite::types::Value;

const T0: &str = "2026-04-01T00:00:00Z";
const T1: &str = "2026-04-02T00:00:00Z";
const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const SHA_B: &str = "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB";

fn seed(conn: &Connection) {
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'alice');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, node_id, org_id, name, full_name) VALUES (1, 'R1', 1, 'r', 'acme/r');
         INSERT INTO pull_request (node_id, repo_id, number, title, url, state, created_at,
             remote_updated_at, summary_fetched_at)
           VALUES ('PR1', 1, 1, 'one', 'u', 'OPEN', 't', 't', 't'),
                  ('PR2', 1, 2, 'two', 'u', 'OPEN', 't', 't', 't');",
    )
    .unwrap();
}

fn comment(id: &str, author: &str, at: &str) -> CommentRow {
    CommentRow {
        id: id.into(),
        author_login: Some(author.into()),
        body: Some(format!("body of {id}")),
        url: Some(format!("https://github.com/acme/r/pull/1#{id}")),
        created_at: at.into(),
    }
}

fn event(id: &str, kind: &str, actor: Option<&str>, is_bot: bool) -> EventRow {
    EventRow {
        id: id.into(),
        kind: kind.into(),
        actor_login: actor.map(Into::into),
        actor_is_bot: is_bot,
        occurred_at: "2026-03-05T10:00:00Z".into(),
        head_sha: Some(SHA_A.into()),
        payload: Some(r#"{"state":"APPROVED"}"#.into()),
    }
}

fn check(id: &str, conclusion: &str) -> CheckRunRow {
    CheckRunRow {
        id: id.into(),
        head_sha: SHA_A.into(),
        name: format!("ci / {id}"),
        status: Some("COMPLETED".into()),
        conclusion: Some(conclusion.into()),
        is_required: Some(true),
        details_url: Some(format!("https://github.com/acme/r/runs/{id}")),
        completed_at: Some("2026-03-05T11:00:00Z".into()),
    }
}

/// The fixture: two of everything, so one can be removed on re-sync.
fn fixture(pr: &str) -> PrDetail {
    let p = |s: &str| format!("{pr}-{s}");
    PrDetail {
        pr_node_id: pr.into(),
        reviews: vec![
            ReviewRow {
                id: p("RV1"),
                author_login: Some("Bob".into()),
                state: "CHANGES_REQUESTED".into(),
                commit_sha: Some(SHA_A.into()),
                submitted_at: Some("2026-03-02T00:00:00Z".into()),
            },
            ReviewRow {
                id: p("RV2"),
                author_login: Some("carol".into()),
                state: "APPROVED".into(),
                commit_sha: None,
                submitted_at: None,
            },
        ],
        threads: vec![
            ThreadRow {
                id: p("TH1"),
                path: Some("src/main.rs".into()),
                line: Some(12),
                old_side: true,
                start_line: Some(10),
                start_old_side: true,
                is_resolved: false,
                is_outdated: false,
                comments: vec![
                    comment(&p("TC2"), "alice", "2026-03-03T00:00:00Z"),
                    comment(&p("TC1"), "Bob", "2026-03-02T00:00:00Z"),
                ],
            },
            ThreadRow {
                id: p("TH2"),
                path: None,
                line: None,
                old_side: false,
                start_line: None,
                start_old_side: false,
                is_resolved: true,
                is_outdated: true,
                comments: vec![comment(&p("TC3"), "carol", "2026-03-04T00:00:00Z")],
            },
        ],
        comments: vec![
            comment(&p("C1"), "bob", "2026-03-01T00:00:00Z"),
            comment(&p("C2"), "dependabot[bot]", "2026-03-01T01:00:00Z"),
        ],
        check_runs: vec![check(&p("CR1"), "FAILURE"), check(&p("CR2"), "SUCCESS")],
        events: vec![
            event(&p("E1"), "REVIEW", Some("Bob"), false),
            event(&p("E2"), "COMMENT", Some("dependabot[bot]"), false),
            event(&p("E3"), "CHECK_FAILED", Some("github-actions"), true),
            event(&p("E4"), "COMMIT_PUSHED", None, false),
        ],
    }
}

fn batch(prs: &[&str]) -> DetailBatch {
    DetailBatch {
        prs: prs.iter().map(|p| fixture(p)).collect(),
    }
}

fn ids(conn: &Connection, table: &str, pr: &str) -> Vec<String> {
    let mut st = conn
        .prepare(&format!(
            "SELECT id FROM {table} WHERE pr_id = ?1 ORDER BY id"
        ))
        .unwrap();
    st.query_map([pr], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// Every row of every remote and local table, rowid included, for exact
/// before/after comparisons.
fn snapshot(conn: &Connection) -> Vec<(String, Vec<Value>)> {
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
        let rows = st
            .query_map([], |r| {
                (0..n)
                    .map(|i| r.get::<_, Value>(i))
                    .collect::<Result<Vec<_>, _>>()
            })
            .unwrap();
        for row in rows {
            out.push((t.to_string(), row.unwrap()));
        }
    }
    out
}

// --- S12 clause 1 (#44): storing a PR's detail replaces its reviews, threads, comments and check runs atomically and removes ones no longer present ---

#[test]
fn clause1_store_detail_replaces_children_and_removes_absent_ones() {
    let conn = open_in_memory().unwrap();
    seed(&conn);
    store_detail(&conn, &batch(&["PR1", "PR2"]), T0).unwrap();
    assert_eq!(ids(&conn, "review", "PR1"), ["PR1-RV1", "PR1-RV2"]);
    assert_eq!(ids(&conn, "review_thread", "PR1"), ["PR1-TH1", "PR1-TH2"]);
    assert_eq!(
        ids(&conn, "comment", "PR1"),
        ["PR1-C1", "PR1-C2", "PR1-TC1", "PR1-TC2", "PR1-TC3"]
    );
    assert_eq!(ids(&conn, "check_run", "PR1"), ["PR1-CR1", "PR1-CR2"]);

    // Re-sync PR1 with one of each gone and one review changed.
    let mut next = fixture("PR1");
    next.reviews.remove(1);
    next.reviews[0].state = "APPROVED".into();
    next.threads.remove(1); // TH2 and its comment TC3
    next.threads[0].comments.remove(0); // TC2
    next.comments.remove(1); // C2
    next.check_runs.remove(0); // CR1
    store_detail(&conn, &DetailBatch { prs: vec![next] }, T1).unwrap();

    assert_eq!(ids(&conn, "review", "PR1"), ["PR1-RV1"]);
    assert_eq!(ids(&conn, "review_thread", "PR1"), ["PR1-TH1"]);
    assert_eq!(ids(&conn, "comment", "PR1"), ["PR1-C1", "PR1-TC1"]);
    assert_eq!(ids(&conn, "check_run", "PR1"), ["PR1-CR2"]);
    let state: String = conn
        .query_row("SELECT state FROM review WHERE id = 'PR1-RV1'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(state, "APPROVED");
    let (count, last): (i64, String) = conn
        .query_row(
            "SELECT comment_count, last_comment_author FROM review_thread WHERE id = 'PR1-TH1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((count, last.as_str()), (1, "Bob"));
    let fetched: String = conn
        .query_row(
            "SELECT detail_fetched_at FROM pull_request WHERE node_id = 'PR1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(fetched, T1);

    // PR2 was not in the second batch and keeps all its rows.
    assert_eq!(ids(&conn, "review", "PR2").len(), 2);
    assert_eq!(ids(&conn, "comment", "PR2").len(), 5);
    assert_eq!(ids(&conn, "check_run", "PR2").len(), 2);
}

#[test]
fn clause1_empty_detail_removes_every_child_row() {
    let conn = open_in_memory().unwrap();
    seed(&conn);
    store_detail(&conn, &batch(&["PR1"]), T0).unwrap();
    let empty = PrDetail {
        pr_node_id: "PR1".into(),
        ..PrDetail::default()
    };
    store_detail(&conn, &DetailBatch { prs: vec![empty] }, T1).unwrap();
    for t in ["review", "review_thread", "comment", "check_run"] {
        assert!(ids(&conn, t, "PR1").is_empty(), "{t} rows remain");
    }
}

#[test]
fn clause1_fixture_round_trips_through_load_detail() {
    let conn = open_in_memory().unwrap();
    seed(&conn);
    store_detail(&conn, &batch(&["PR1"]), T0).unwrap();
    let got = load_detail(&conn, "PR1").unwrap().unwrap();
    let mut want = fixture("PR1");
    want.reviews.sort_by(|a, b| a.id.cmp(&b.id));
    for t in &mut want.threads {
        t.comments
            .sort_by(|a, b| (&a.created_at, &a.id).cmp(&(&b.created_at, &b.id)));
    }
    want.comments.sort_by(|a, b| a.id.cmp(&b.id));
    // Bot suffix sets actor_is_bot even when the flag was false.
    want.events[1].actor_is_bot = true;
    assert_eq!(got, want);
    // Storing what was loaded changes nothing.
    let before = snapshot(&conn);
    store_detail(&conn, &DetailBatch { prs: vec![got] }, T0).unwrap();
    assert_eq!(snapshot(&conn), before);
    assert_eq!(load_detail(&conn, "NOPE").unwrap(), None);
}

#[test]
fn clause1_thread_summary_is_derived_from_comments_and_shas_fold() {
    let conn = open_in_memory().unwrap();
    seed(&conn);
    let mut d = fixture("PR1");
    d.check_runs[0].head_sha = SHA_B.into();
    store_detail(&conn, &DetailBatch { prs: vec![d] }, T0).unwrap();
    let row: (String, String, String, i64) = conn
        .query_row(
            "SELECT root_author_login, last_comment_author, last_comment_at, comment_count
             FROM review_thread WHERE id = 'PR1-TH1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!(
        row,
        (
            "Bob".into(),
            "alice".into(),
            "2026-03-03T00:00:00Z".into(),
            2
        )
    );
    let sha: String = conn
        .query_row(
            "SELECT head_sha FROM check_run WHERE id = 'PR1-CR1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(sha, SHA_B.to_ascii_lowercase());
}

#[test]
fn clause1_long_body_is_cut_to_a_preview_without_control_chars() {
    let conn = open_in_memory().unwrap();
    seed(&conn);
    let mut d = fixture("PR1");
    d.comments[0].body = Some(format!("a\u{0}b\u{1b}\n{}", "é".repeat(400)));
    store_detail(&conn, &DetailBatch { prs: vec![d] }, T0).unwrap();
    let body: String = conn
        .query_row(
            "SELECT body_preview FROM comment WHERE id = 'PR1-C1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(body.chars().count(), MAX_BODY_PREVIEW_CHARS);
    assert!(body.starts_with("ab\n"));
}

#[test]
fn clause1_replacement_is_atomic_when_a_later_pr_fails() {
    let conn = open_in_memory().unwrap();
    seed(&conn);
    store_detail(&conn, &batch(&["PR1"]), T0).unwrap();
    let before = snapshot(&conn);
    // PR1 would lose rows, then PR9 (not stored) fails mid-transaction.
    let mut shrunk = fixture("PR1");
    shrunk.reviews.clear();
    shrunk.check_runs.clear();
    let mut b = DetailBatch { prs: vec![shrunk] };
    b.prs.push(fixture("PR9"));
    let err = store_detail(&conn, &b, T1).unwrap_err();
    assert!(
        matches!(err, DbError::UnknownPr(ref p) if p == "PR9"),
        "{err:?}"
    );
    assert_eq!(snapshot(&conn), before);
}

#[test]
fn clause1_allow_list_refuses_bad_text_before_writing() {
    type Breaker = fn(&mut PrDetail);
    let cases: [(&str, Breaker); 17] = [
        ("pr id with space", |d| d.pr_node_id = "PR 1".into()),
        ("review id with NUL", |d| d.reviews[0].id = "RV\u{0}".into()),
        ("review id too long", |d| {
            d.reviews[0].id = "x".repeat(MAX_ID_LEN + 1)
        }),
        ("review login with space", |d| {
            d.reviews[0].author_login = Some("bo b".into())
        }),
        ("review login too long", |d| {
            d.reviews[0].author_login = Some("a".repeat(40))
        }),
        ("review state not listed", |d| {
            d.reviews[0].state = "approved".into()
        }),
        ("review sha not hex", |d| {
            d.reviews[0].commit_sha = Some("z".repeat(40))
        }),
        ("thread path control", |d| {
            d.threads[0].path = Some("a\u{7}b".into())
        }),
        ("thread line zero", |d| d.threads[0].line = Some(0)),
        ("comment url http", |d| {
            d.comments[0].url = Some("http://x".into())
        }),
        ("comment time shape", |d| {
            d.comments[0].created_at = "2026-03-01".into()
        }),
        ("check conclusion", |d| {
            d.check_runs[0].conclusion = Some("OK".into())
        }),
        ("check name too long", |d| {
            d.check_runs[0].name = "n".repeat(MAX_NAME_CHARS + 1)
        }),
        ("bot suffix not lower case", |d| {
            d.events[0].actor_login = Some("renovate[BOT]".into());
        }),
        ("event kind", |d| d.events[0].kind = "DROP TABLE".into()),
        ("event payload array", |d| {
            d.events[0].payload = Some("[1]".into())
        }),
        ("duplicate comment id", |d| {
            d.comments[1].id = d.threads[0].comments[0].id.clone();
        }),
    ];
    for (name, breaker) in cases {
        let conn = open_in_memory().unwrap();
        seed(&conn);
        let before = snapshot(&conn);
        let mut d = fixture("PR1");
        breaker(&mut d);
        let err = store_detail(&conn, &DetailBatch { prs: vec![d] }, T0).unwrap_err();
        assert!(
            matches!(err, DbError::InvalidDetail { .. }),
            "{name}: {err:?}"
        );
        assert_eq!(snapshot(&conn), before, "{name}: something was written");
    }
}

// --- S12 clause 2 (#44): pr_event rows carry actor_is_bot and a re-run leaves them unchanged ---

#[test]
fn clause2_pr_event_rows_carry_actor_is_bot() {
    let conn = open_in_memory().unwrap();
    seed(&conn);
    let mut d = fixture("PR1");
    d.events
        .push(event("PR1-E5", "COMMENT", Some("Renovate[bot]"), false));
    store_detail(&conn, &DetailBatch { prs: vec![d] }, T0).unwrap();
    let mut st = conn
        .prepare("SELECT id, actor_login, actor_is_bot FROM pr_event ORDER BY id")
        .unwrap();
    let rows: Vec<(String, Option<String>, i64)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let want: Vec<(String, Option<String>, i64)> = vec![
        ("PR1-E1".into(), Some("Bob".into()), 0),
        ("PR1-E2".into(), Some("dependabot[bot]".into()), 1),
        ("PR1-E3".into(), Some("github-actions".into()), 1),
        ("PR1-E4".into(), None, 0),
        ("PR1-E5".into(), Some("Renovate[bot]".into()), 1),
    ];
    assert_eq!(rows, want);
}

#[test]
fn clause2_rerun_leaves_pr_event_rows_unchanged() {
    let conn = open_in_memory().unwrap();
    seed(&conn);
    store_detail(&conn, &batch(&["PR1", "PR2"]), T0).unwrap();
    let events = |c: &Connection| -> Vec<Vec<Value>> {
        snapshot(c)
            .into_iter()
            .filter(|(t, _)| t == "pr_event")
            .map(|(_, r)| r)
            .collect()
    };
    let before = events(&conn);
    assert_eq!(before.len(), 8);
    store_detail(&conn, &batch(&["PR1", "PR2"]), T1).unwrap();
    store_detail(&conn, &batch(&["PR1", "PR2"]), T1).unwrap();
    assert_eq!(events(&conn), before, "rowids and every column unchanged");

    // Events are history: a later fetch that no longer lists one keeps it.
    let mut d = fixture("PR1");
    d.events.clear();
    store_detail(&conn, &DetailBatch { prs: vec![d] }, T1).unwrap();
    assert_eq!(events(&conn), before);
}

/// A commit is dated by its author, not by its push: one that shows up after
/// the PR was read counts from that read on, and keeps that date.
#[test]
fn a_commit_first_seen_after_a_read_is_dated_no_earlier_than_it() {
    let conn = open_in_memory().unwrap();
    seed(&conn);
    let at = |id: &str| -> String {
        conn.query_row(
            "SELECT occurred_at FROM pr_event WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .unwrap()
    };
    let mut d = fixture("PR1");
    let made = d.events[3].occurred_at.clone();
    store_detail(
        &conn,
        &DetailBatch {
            prs: vec![d.clone()],
        },
        T0,
    )
    .unwrap();
    assert_eq!(at("PR1-E4"), made, "the first read keeps the commit's date");
    d.events.push(event("PR1-E5", "COMMIT_PUSHED", None, false));
    d.events.push(event("PR1-E6", "FORCE_PUSHED", None, false));
    for _ in 0..2 {
        store_detail(
            &conn,
            &DetailBatch {
                prs: vec![d.clone()],
            },
            T1,
        )
        .unwrap();
        assert_eq!(at("PR1-E4"), made);
        assert_eq!(at("PR1-E5"), T0);
        assert_eq!(at("PR1-E6"), made, "other events have their real time");
    }
}
