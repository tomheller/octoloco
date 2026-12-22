//! I1, U1 (#66): inbox rows carry the repo full name, CI state, review
//! decision and size read from the stored `repo` and `pull_request` rows;
//! a value not stored stays `None`, and buckets are unchanged.

use std::collections::BTreeMap;

use rusqlite::Connection;

use super::query::{InboxBucket, InboxCounts, InboxFilter, InboxItem, inbox_counts, inbox_list};
use super::store::recompute_derived;
use crate::db::open_in_memory;

const T1: &str = "2026-11-10T01:00:00Z";
const NOW: &str = "2026-11-12T00:00:00Z";
const HEAD: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

/// The stored PR columns this item reads.
struct P<'a> {
    id: &'a str,
    repo: i64,
    number: i64,
    state: &'a str,
    ci: Option<&'a str>,
    decision: Option<&'a str>,
    additions: Option<i64>,
    deletions: Option<i64>,
}

fn pr<'a>(id: &'a str, repo: i64, number: i64) -> P<'a> {
    P {
        id,
        repo,
        number,
        state: "OPEN",
        ci: None,
        decision: None,
        additions: None,
        deletions: None,
    }
}

fn add(conn: &Connection, p: &P) {
    conn.execute(
        "INSERT INTO pull_request (node_id, repo_id, number, title, url, author_login, state,
             is_draft, head_sha, ci_state, review_decision, additions, deletions,
             created_at, remote_updated_at, summary_fetched_at)
         VALUES (?1, ?2, ?3, ?1, 'https://example.invalid/' || ?1, 'tom', ?4,
             0, ?5, ?6, ?7, ?8, ?9, ?10, ?10, ?10)",
        rusqlite::params![
            p.id,
            p.repo,
            p.number,
            p.state,
            HEAD,
            p.ci,
            p.decision,
            p.additions,
            p.deletions,
            T1
        ],
    )
    .unwrap();
}

/// Repos with look-alike names: same repo name in two orgs, and names that
/// are prefixes of each other. Repo 9 is ignored.
fn base() -> Connection {
    let conn = open_in_memory().unwrap();
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'tom');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO org (id, account_id, login) VALUES (2, 1, 'acme-labs');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'web', 'acme/web');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (2, 1, 'web-app', 'acme/web-app');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (3, 2, 'web', 'acme-labs/web');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (4, 1, 'webapp', 'acme/webapp');
         INSERT INTO repo (id, org_id, name, full_name, is_ignored)
             VALUES (9, 1, 'old', 'acme/old', 1);",
    )
    .unwrap();
    conn
}

fn derive_all(conn: &mut Connection, ids: &[&str]) {
    let ids: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
    let tx = conn.transaction().unwrap();
    recompute_derived(&tx, &ids, "tom", NOW).unwrap();
    tx.commit().unwrap();
}

/// Every listed row, by node id, across all four buckets.
fn rows(conn: &mut Connection) -> BTreeMap<String, InboxItem> {
    let mut out = BTreeMap::new();
    for b in [
        InboxBucket::NeedsMe,
        InboxBucket::Pinned,
        InboxBucket::Waiting,
        InboxBucket::Done,
    ] {
        for i in inbox_list(conn, "tom", &InboxFilter::bucket(b)).unwrap() {
            out.insert(i.node_id.clone(), i);
        }
    }
    out
}

fn lists(conn: &mut Connection) -> Vec<Vec<String>> {
    [
        InboxBucket::NeedsMe,
        InboxBucket::Pinned,
        InboxBucket::Waiting,
        InboxBucket::Done,
    ]
    .into_iter()
    .map(|b| {
        inbox_list(conn, "tom", &InboxFilter::bucket(b))
            .unwrap()
            .into_iter()
            .map(|i| i.node_id)
            .collect()
    })
    .collect()
}

// --- I1 clause 1 (#66): rows carry repo full name, ci_state, review_decision, additions, deletions; missing stays None ---

#[test]
fn i1_c1_rows_carry_ci_review_and_size_from_the_stored_pr() {
    let mut conn = base();
    add(
        &conn,
        &P {
            ci: Some("FAILURE"),
            decision: Some("CHANGES_REQUESTED"),
            additions: Some(120),
            deletions: Some(7),
            ..pr("A", 1, 1)
        },
    );
    add(
        &conn,
        &P {
            ci: Some("SUCCESS"),
            decision: Some("APPROVED"),
            additions: Some(3),
            deletions: Some(45),
            ..pr("B", 1, 2)
        },
    );
    derive_all(&mut conn, &["A", "B"]);
    let got = rows(&mut conn);
    let a = &got["A"];
    assert_eq!(a.repo_full_name, "acme/web");
    assert_eq!(a.ci_state.as_deref(), Some("FAILURE"));
    assert_eq!(a.review_decision.as_deref(), Some("CHANGES_REQUESTED"));
    assert_eq!((a.additions, a.deletions), (Some(120), Some(7)));
    let b = &got["B"];
    assert_eq!(b.ci_state.as_deref(), Some("SUCCESS"));
    assert_eq!(b.review_decision.as_deref(), Some("APPROVED"));
    assert_eq!((b.additions, b.deletions), (Some(3), Some(45)));
}

#[test]
fn i1_c1_null_columns_stay_none_and_zero_stays_some_zero() {
    let mut conn = base();
    // Nothing stored.
    add(&conn, &pr("N", 1, 1));
    // Zero-line PR: stored zeros, not missing.
    add(
        &conn,
        &P {
            additions: Some(0),
            deletions: Some(0),
            ..pr("Z", 1, 2)
        },
    );
    // CI unknown but a review decision; additions known, deletions not.
    add(
        &conn,
        &P {
            decision: Some("REVIEW_REQUIRED"),
            additions: Some(5),
            ..pr("D", 1, 3)
        },
    );
    // CI known, no review decision.
    add(
        &conn,
        &P {
            ci: Some("PENDING"),
            ..pr("C", 1, 4)
        },
    );
    // Empty strings stored: read as absent, never Some("").
    add(
        &conn,
        &P {
            ci: Some(""),
            decision: Some(""),
            ..pr("E", 1, 5)
        },
    );
    derive_all(&mut conn, &["N", "Z", "D", "C", "E"]);
    let got = rows(&mut conn);
    let n = &got["N"];
    assert_eq!(n.ci_state, None);
    assert_eq!(n.review_decision, None);
    assert_eq!((n.additions, n.deletions), (None, None));
    let z = &got["Z"];
    assert_eq!((z.additions, z.deletions), (Some(0), Some(0)));
    let d = &got["D"];
    assert_eq!(d.ci_state, None);
    assert_eq!(d.review_decision.as_deref(), Some("REVIEW_REQUIRED"));
    assert_eq!((d.additions, d.deletions), (Some(5), None));
    let c = &got["C"];
    assert_eq!(c.ci_state.as_deref(), Some("PENDING"));
    assert_eq!(c.review_decision, None);
    let e = &got["E"];
    assert_eq!(e.ci_state, None);
    assert_eq!(e.review_decision, None);
}

#[test]
fn i1_c1_repo_full_name_is_the_prs_own_repo_among_lookalikes() {
    let mut conn = base();
    // Same PR number in every repo.
    add(&conn, &pr("R1", 1, 7));
    add(&conn, &pr("R2", 2, 7));
    add(&conn, &pr("R3", 3, 7));
    add(&conn, &pr("R4", 4, 7));
    derive_all(&mut conn, &["R1", "R2", "R3", "R4"]);
    let got = rows(&mut conn);
    let names: Vec<(&str, i64, &str)> = got
        .values()
        .map(|i| (i.node_id.as_str(), i.repo_id, i.repo_full_name.as_str()))
        .collect();
    assert_eq!(
        names,
        [
            ("R1", 1, "acme/web"),
            ("R2", 2, "acme/web-app"),
            ("R3", 3, "acme-labs/web"),
            ("R4", 4, "acme/webapp"),
        ]
    );
    // The repo filter returns the same name for its repo.
    for (repo, want) in [(1, "acme/web"), (3, "acme-labs/web")] {
        let f = InboxFilter {
            bucket: InboxBucket::Waiting,
            repo_id: Some(repo),
        };
        let listed = inbox_list(&mut conn, "tom", &f).unwrap();
        assert_eq!(listed.len(), 1, "repo {repo}");
        assert_eq!(listed[0].repo_full_name, want);
    }
}

// --- I1 clause 2 (#66): bucket contents, ordering and counts unchanged; ignored/closed rules unchanged ---

#[test]
fn i1_c2_closed_and_ignored_prs_stay_out_with_new_columns_stored() {
    let mut conn = base();
    let full = |id, repo, number, state| P {
        state,
        ci: Some("FAILURE"),
        decision: Some("APPROVED"),
        additions: Some(1),
        deletions: Some(1),
        ..pr(id, repo, number)
    };
    add(&conn, &full("OPEN1", 1, 1, "OPEN"));
    add(&conn, &full("CLOSED", 1, 2, "CLOSED"));
    add(&conn, &full("MERGED", 1, 3, "MERGED"));
    add(&conn, &full("IGNORED", 9, 1, "OPEN"));
    derive_all(&mut conn, &["OPEN1", "CLOSED", "MERGED", "IGNORED"]);
    let got: Vec<String> = rows(&mut conn).into_keys().collect();
    assert_eq!(got, ["OPEN1"]);
    let c = inbox_counts(&mut conn, "tom").unwrap();
    assert_eq!(
        c,
        InboxCounts {
            needs_me: 1,
            pinned: 0,
            waiting: 0,
            done: 0,
            snoozed: 0,
        }
    );
}

#[test]
fn i1_c2_new_columns_do_not_move_rows_between_buckets_or_reorder() {
    let mut conn = base();
    for (id, repo, n) in [("A", 1, 1), ("B", 2, 1), ("C", 3, 1), ("D", 4, 1)] {
        add(&conn, &pr(id, repo, n));
    }
    conn.execute(
        "INSERT INTO pr_local_state (pr_id, disposition, pinned) VALUES ('C', 'INBOX', 1)",
        [],
    )
    .unwrap();
    derive_all(&mut conn, &["A", "B", "C", "D"]);
    let before = lists(&mut conn);
    let counts = inbox_counts(&mut conn, "tom").unwrap();
    // Fill the read-only columns after the derive: the lists read them
    // but must not filter or sort on them.
    conn.execute_batch(
        "UPDATE pull_request SET ci_state = 'SUCCESS', review_decision = 'APPROVED',
             additions = 999, deletions = 0 WHERE node_id = 'D';
         UPDATE pull_request SET additions = 0 WHERE node_id = 'A';
         UPDATE repo SET full_name = 'zzz/last' WHERE id = 2;",
    )
    .unwrap();
    assert_eq!(lists(&mut conn), before);
    assert_eq!(inbox_counts(&mut conn, "tom").unwrap(), counts);
}

// --- I1 clause 1 (#69): a non-integer additions/deletions reads as None for that row and never fails inbox_list or inbox_counts ---

/// Good rows beside rows whose size columns hold text, a real and a blob
/// (the table is not STRICT, so SQLite stores them as given).
fn bad_size_fixture() -> Connection {
    let mut conn = base();
    let sized = |id, n, a, d| P {
        additions: a,
        deletions: d,
        ..pr(id, 1, n)
    };
    add(&conn, &sized("GOOD", 1, Some(120), Some(7)));
    add(&conn, &sized("ZERO", 2, Some(0), Some(0)));
    add(&conn, &sized("NULL", 3, None, None));
    add(&conn, &sized("TEXT", 4, None, Some(3)));
    add(&conn, &sized("REAL", 5, Some(9), None));
    add(&conn, &sized("BLOB", 6, None, None));
    conn.execute_batch(
        "UPDATE pull_request SET additions = 'many' WHERE node_id = 'TEXT';
         UPDATE pull_request SET deletions = 1.5 WHERE node_id = 'REAL';
         UPDATE pull_request SET additions = X'00ff', deletions = '' WHERE node_id = 'BLOB';",
    )
    .unwrap();
    derive_all(&mut conn, &["GOOD", "ZERO", "NULL", "TEXT", "REAL", "BLOB"]);
    conn
}

#[test]
fn i1_c1_69_fixture_really_stores_non_integer_sizes() {
    let conn = bad_size_fixture();
    let types: Vec<(String, String, String)> = conn
        .prepare(
            "SELECT node_id, typeof(additions), typeof(deletions) FROM pull_request
             WHERE node_id IN ('TEXT', 'REAL', 'BLOB') ORDER BY node_id",
        )
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let want = [
        ("BLOB", "blob", "text"),
        ("REAL", "integer", "real"),
        ("TEXT", "text", "integer"),
    ];
    let want: Vec<(String, String, String)> = want
        .iter()
        .map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string()))
        .collect();
    assert_eq!(types, want);
}

#[test]
fn i1_c1_69_non_integer_size_reads_none_beside_good_rows() {
    let mut conn = bad_size_fixture();
    let got = rows(&mut conn);
    assert_eq!(got.len(), 6, "every row listed, none dropped");
    let size = |id: &str| (got[id].additions, got[id].deletions);
    assert_eq!(size("GOOD"), (Some(120), Some(7)));
    assert_eq!(size("ZERO"), (Some(0), Some(0)));
    assert_eq!(size("NULL"), (None, None));
    assert_eq!(size("TEXT"), (None, Some(3)));
    assert_eq!(size("REAL"), (Some(9), None));
    assert_eq!(size("BLOB"), (None, None));
}

#[test]
fn i1_c1_69_inbox_list_and_counts_do_not_fail_on_non_integer_size() {
    let mut conn = bad_size_fixture();
    let mut listed = 0;
    for b in [
        InboxBucket::NeedsMe,
        InboxBucket::Pinned,
        InboxBucket::Waiting,
        InboxBucket::Done,
    ] {
        listed += inbox_list(&mut conn, "tom", &InboxFilter::bucket(b))
            .expect("inbox_list must not fail on a bad size")
            .len();
    }
    let c = inbox_counts(&mut conn, "tom").expect("inbox_counts must not fail on a bad size");
    assert_eq!(c.needs_me + c.pinned + c.waiting + c.done, listed);
    assert_eq!(listed, 6);
    // Same counts as when the bad values are cleared to NULL.
    conn.execute_batch(
        "UPDATE pull_request SET additions = NULL WHERE typeof(additions) <> 'integer';
         UPDATE pull_request SET deletions = NULL WHERE typeof(deletions) <> 'integer';",
    )
    .unwrap();
    assert_eq!(inbox_counts(&mut conn, "tom").unwrap(), c);
}

// --- I1 clause 2 (#69): whitespace-only ci_state/review_decision reads as None (derive's unknown rule); real values keep their text ---

#[test]
fn i1_c2_69_whitespace_only_ci_and_decision_read_none() {
    let mut conn = base();
    let blanks = [" ", "\t", "\n", "\r", " \t\r\n "];
    let ids: Vec<String> = (0..blanks.len()).map(|i| format!("W{i}")).collect();
    for (i, blank) in blanks.iter().enumerate() {
        add(
            &conn,
            &P {
                ci: Some(blank),
                decision: Some(blank),
                ..pr(&ids[i], 1, i as i64 + 1)
            },
        );
    }
    add(&conn, &pr("NULL", 2, 1));
    let mut all: Vec<&str> = ids.iter().map(String::as_str).collect();
    all.push("NULL");
    derive_all(&mut conn, &all);
    let got = rows(&mut conn);
    let null = &got["NULL"];
    for (i, blank) in blanks.iter().enumerate() {
        let w = &got[&ids[i]];
        assert_eq!(w.ci_state, None, "ci_state {blank:?}");
        assert_eq!(w.review_decision, None, "review_decision {blank:?}");
        // Derive treats the same value as unknown: same result as NULL.
        assert_eq!(
            (&w.bucket, &w.reason, w.urgency),
            (&null.bucket, &null.reason, null.urgency),
            "derive on {blank:?}"
        );
    }
}

#[test]
fn i1_c2_69_real_ci_and_decision_keep_their_original_text() {
    let mut conn = base();
    add(
        &conn,
        &P {
            ci: Some("success"),
            decision: Some(" Approved\n"),
            ..pr("A", 1, 1)
        },
    );
    add(
        &conn,
        &P {
            ci: Some("FAILURE"),
            decision: Some("CHANGES_REQUESTED"),
            ..pr("B", 1, 2)
        },
    );
    derive_all(&mut conn, &["A", "B"]);
    let got = rows(&mut conn);
    assert_eq!(got["A"].ci_state.as_deref(), Some("success"));
    assert_eq!(got["A"].review_decision.as_deref(), Some(" Approved\n"));
    assert_eq!(got["B"].ci_state.as_deref(), Some("FAILURE"));
    assert_eq!(
        got["B"].review_decision.as_deref(),
        Some("CHANGES_REQUESTED")
    );
}

// --- I1 clause 3 (#69): ORDER BY pinned first, then urgency descending, then most recent update first ---

/// Four NEEDS_ME rows whose node ids sort against every key (so the
/// `node_id` tiebreak cannot mask a changed key):
/// * `Z_PIN`: pinned, lowest urgency, oldest update.
/// * `Y_HIGH`: urgency 50, oldest update.
/// * `B_NEW`: urgency 10, newest update.
/// * `A_OLD`: urgency 10, middle update.
fn order_fixture() -> Connection {
    let mut conn = base();
    let ids = ["Z_PIN", "Y_HIGH", "B_NEW", "A_OLD"];
    for (i, id) in ids.iter().enumerate() {
        add(&conn, &pr(id, 1, i as i64 + 1));
    }
    derive_all(&mut conn, &ids);
    conn.execute_batch(
        "UPDATE pr_derived SET bucket = 'NEEDS_ME';
         UPDATE pr_derived SET urgency = 0 WHERE pr_id = 'Z_PIN';
         UPDATE pr_derived SET urgency = 50 WHERE pr_id = 'Y_HIGH';
         UPDATE pr_derived SET urgency = 10 WHERE pr_id IN ('B_NEW', 'A_OLD');
         UPDATE pull_request SET remote_updated_at = '2026-11-01T00:00:00Z'
             WHERE node_id IN ('Z_PIN', 'Y_HIGH');
         UPDATE pull_request SET remote_updated_at = '2026-11-11T00:00:00Z' WHERE node_id = 'B_NEW';
         UPDATE pull_request SET remote_updated_at = '2026-11-05T00:00:00Z' WHERE node_id = 'A_OLD';
         INSERT INTO pr_local_state (pr_id, disposition, pinned) VALUES ('Z_PIN', 'INBOX', 1);",
    )
    .unwrap();
    conn
}

fn needs_me(conn: &mut Connection) -> Vec<String> {
    inbox_list(conn, "tom", &InboxFilter::bucket(InboxBucket::NeedsMe))
        .unwrap()
        .into_iter()
        .map(|i| i.node_id)
        .collect()
}

#[test]
fn i1_c3_69_order_pinned_first_despite_lowest_urgency_and_oldest() {
    let mut conn = order_fixture();
    let got = needs_me(&mut conn);
    assert_eq!(got[0], "Z_PIN", "{got:?}");
    assert_eq!(got, ["Z_PIN", "Y_HIGH", "B_NEW", "A_OLD"]);
}

#[test]
fn i1_c3_69_order_higher_urgency_before_lower_urgency() {
    let mut conn = order_fixture();
    let got = needs_me(&mut conn);
    // Y_HIGH is older than both urgency-10 rows yet comes first.
    assert_eq!(&got[1..], ["Y_HIGH", "B_NEW", "A_OLD"]);
}

#[test]
fn i1_c3_69_order_most_recent_update_first_within_urgency() {
    let mut conn = order_fixture();
    let got = needs_me(&mut conn);
    // Same urgency: B_NEW (newer) before A_OLD, against node id order.
    assert_eq!(&got[2..], ["B_NEW", "A_OLD"]);
    // Pin A_OLD too: among pinned rows recency still decides.
    conn.execute(
        "INSERT INTO pr_local_state (pr_id, disposition, pinned) VALUES ('A_OLD', 'INBOX', 1)",
        [],
    )
    .unwrap();
    conn.execute(
        "UPDATE pr_derived SET urgency = 0 WHERE pr_id = 'A_OLD'",
        [],
    )
    .unwrap();
    let pinned: Vec<String> =
        inbox_list(&mut conn, "tom", &InboxFilter::bucket(InboxBucket::Pinned))
            .unwrap()
            .into_iter()
            .map(|i| i.node_id)
            .collect();
    assert_eq!(pinned, ["A_OLD", "Z_PIN"]);
}

// --- I9, I13 (#109): buckets per filter on a fixture set; counts agree; pinned first ---

/// One PR per case. `(id, repo, state, bucket, urgency)`, then local state.
/// * N1, N2: Needs me in the inbox; W1 Waiting (highest urgency of its list).
/// * W2: pinned Waiting. D1: done. D2: done and pinned.
/// * R1: done, pinned, resurfaced by alice after the watermark.
/// * R2: done; only my own later event, so it stays done.
/// * S1: pinned, snoozed into the future. S2: pinned, snooze expired.
/// * S3: snoozed into the future. C1: closed and pinned. G1: ignored repo.
fn bucket_fixture() -> Connection {
    let mut conn = base();
    let cases: [(&str, i64, &str, &str, i64); 13] = [
        ("N1", 1, "OPEN", "NEEDS_ME", 30),
        ("N2", 2, "OPEN", "NEEDS_ME", 20),
        ("W1", 1, "OPEN", "WAITING", 40),
        ("W2", 2, "OPEN", "WAITING", 5),
        ("D1", 1, "OPEN", "NEEDS_ME", 50),
        ("D2", 2, "OPEN", "WAITING", 3),
        ("R1", 1, "OPEN", "NEEDS_ME", 0),
        ("R2", 1, "OPEN", "NEEDS_ME", 45),
        ("S1", 1, "OPEN", "NEEDS_ME", 7),
        ("S2", 2, "OPEN", "WAITING", 0),
        ("S3", 1, "OPEN", "NEEDS_ME", 60),
        ("C1", 1, "CLOSED", "NEEDS_ME", 70),
        ("G1", 9, "OPEN", "NEEDS_ME", 80),
    ];
    for (n, (id, repo, state, _, _)) in cases.iter().enumerate() {
        add(
            &conn,
            &P {
                state,
                ..pr(id, *repo, n as i64 + 1)
            },
        );
    }
    let ids: Vec<&str> = cases.iter().map(|c| c.0).collect();
    derive_all(&mut conn, &ids);
    for (id, _, _, bucket, urgency) in cases {
        conn.execute(
            "UPDATE pr_derived SET bucket = ?2, urgency = ?3 WHERE pr_id = ?1",
            rusqlite::params![id, bucket, urgency],
        )
        .unwrap();
    }
    conn.execute_batch(
        "INSERT INTO pr_local_state (pr_id, disposition, pinned, handled_until, snoozed_until) VALUES
           ('W2', 'INBOX',   1, NULL, NULL),
           ('D1', 'DONE',    0, '2026-11-10T00:00:00Z', NULL),
           ('D2', 'DONE',    1, '2026-11-10T00:00:00Z', NULL),
           ('R1', 'DONE',    1, '2026-11-10T00:00:00Z', NULL),
           ('R2', 'DONE',    0, '2026-11-10T00:00:00Z', NULL),
           ('S1', 'SNOOZED', 1, NULL, '2999-01-01T00:00:00Z'),
           ('S2', 'SNOOZED', 1, NULL, '2000-01-01T00:00:00Z'),
           ('S3', 'SNOOZED', 0, NULL, '2999-01-01T00:00:00Z'),
           ('C1', 'INBOX',   1, NULL, NULL),
           ('G1', 'INBOX',   1, NULL, NULL);
         INSERT INTO pr_event (id, pr_id, kind, actor_login, occurred_at) VALUES
           ('e1', 'R1', 'COMMENT', 'alice', '2026-11-11T00:00:00Z'),
           ('e2', 'R2', 'COMMENT', 'tom',   '2026-11-11T00:00:00Z'),
           ('e3', 'D1', 'COMMENT', 'alice', '2026-11-10T00:00:00Z');",
    )
    .unwrap();
    conn
}

fn listed(conn: &mut Connection, bucket: InboxBucket, repo_id: Option<i64>) -> Vec<String> {
    inbox_list(conn, "tom", &InboxFilter { bucket, repo_id })
        .unwrap()
        .into_iter()
        .map(|i| i.node_id)
        .collect()
}

#[test]
fn i9_each_bucket_lists_the_right_prs_in_order() {
    let mut conn = bucket_fixture();
    assert_eq!(
        listed(&mut conn, InboxBucket::NeedsMe, None),
        ["R1", "N1", "N2"]
    );
    assert_eq!(
        listed(&mut conn, InboxBucket::Waiting, None),
        ["W2", "S2", "W1"]
    );
    assert_eq!(
        listed(&mut conn, InboxBucket::Pinned, None),
        ["S1", "W2", "D2", "R1", "S2"]
    );
    assert_eq!(
        listed(&mut conn, InboxBucket::Done, None),
        ["D2", "D1", "R2"]
    );
}

#[test]
fn i9_repo_filter_narrows_every_bucket() {
    let mut conn = bucket_fixture();
    let want: [(i64, [&[&str]; 4]); 3] = [
        (1, [&["R1", "N1"], &["S1", "R1"], &["W1"], &["D1", "R2"]]),
        (2, [&["N2"], &["W2", "D2", "S2"], &["W2", "S2"], &["D2"]]),
        (9, [&[], &[], &[], &[]]),
    ];
    let buckets = [
        InboxBucket::NeedsMe,
        InboxBucket::Pinned,
        InboxBucket::Waiting,
        InboxBucket::Done,
    ];
    for (repo, lists) in want {
        for (b, expected) in buckets.into_iter().zip(lists) {
            assert_eq!(
                listed(&mut conn, b, Some(repo)),
                expected,
                "repo {repo} {b:?}"
            );
        }
    }
}

#[test]
fn i9_hidden_closed_and_ignored_prs_are_in_no_bucket() {
    let mut conn = bucket_fixture();
    let all: Vec<String> = lists(&mut conn).into_iter().flatten().collect();
    for gone in ["S3", "C1", "G1"] {
        assert!(!all.contains(&gone.to_string()), "{gone} listed: {all:?}");
    }
    // A future snooze shows only under Pinned; an event at the watermark
    // does not resurface D1; my own later event does not resurface R2.
    let r = rows(&mut conn);
    assert!(!r["S1"].visible && !r["D1"].visible && !r["R2"].visible);
    assert!(r["R1"].visible && r["S2"].visible);
}

#[test]
fn i9_counts_agree_with_the_lists_for_every_bucket() {
    let mut conn = bucket_fixture();
    let l = lists(&mut conn);
    let c = inbox_counts(&mut conn, "tom").unwrap();
    assert_eq!(
        c,
        InboxCounts {
            needs_me: l[0].len(),
            pinned: l[1].len(),
            waiting: l[2].len(),
            done: l[3].len(),
            snoozed: c.snoozed,
        }
    );
    assert_eq!(
        c,
        InboxCounts {
            needs_me: 3,
            pinned: 5,
            waiting: 3,
            done: 3,
            snoozed: 2,
        }
    );
}

#[test]
fn i9_counts_follow_a_disposition_change() {
    let mut conn = bucket_fixture();
    conn.execute(
        "UPDATE pr_local_state SET disposition = 'DONE', handled_until = '2026-11-12T00:00:00Z'
         WHERE pr_id = 'W2'",
        [],
    )
    .unwrap();
    let l = lists(&mut conn);
    let c = inbox_counts(&mut conn, "tom").unwrap();
    assert_eq!((c.waiting, c.done, c.pinned), (2, 4, 5));
    assert_eq!(
        (l[0].len(), l[1].len(), l[2].len(), l[3].len()),
        (c.needs_me, c.pinned, c.waiting, c.done)
    );
    assert_eq!(l[3], ["W2", "D2", "D1", "R2"]);
}

#[test]
fn i13_pinned_sorts_first_whatever_its_disposition() {
    let mut conn = bucket_fixture();
    // Resurfaced DONE (R1, urgency 0) tops Needs me over higher urgency.
    assert_eq!(listed(&mut conn, InboxBucket::NeedsMe, None)[0], "R1");
    // INBOX (W2) and expired SNOOZED (S2) pins top Waiting over W1 (40).
    assert_eq!(
        listed(&mut conn, InboxBucket::Waiting, None)[..2],
        ["W2", "S2"]
    );
    // Pinned DONE (D2, urgency 3) tops Done over D1 (50) and R2 (45).
    assert_eq!(listed(&mut conn, InboxBucket::Done, None)[0], "D2");
    let r = rows(&mut conn);
    assert_eq!(
        [
            &r["R1"].disposition,
            &r["S2"].disposition,
            &r["D2"].disposition,
            &r["W2"].disposition
        ],
        ["DONE", "SNOOZED", "DONE", "INBOX"]
    );
}

#[test]
fn i13_unpinning_drops_a_pr_back_to_its_urgency_place() {
    let mut conn = bucket_fixture();
    conn.execute(
        "UPDATE pr_local_state SET pinned = 0 WHERE pr_id = 'R1'",
        [],
    )
    .unwrap();
    assert_eq!(
        listed(&mut conn, InboxBucket::NeedsMe, None),
        ["N1", "N2", "R1"]
    );
    assert!(!listed(&mut conn, InboxBucket::Pinned, None).contains(&"R1".to_string()));
}
