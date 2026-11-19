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
