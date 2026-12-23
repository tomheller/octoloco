//! #25 (S6, S7): a PR found by several searches stores the union of their
//! participant roles; the review-requested search is not ignorable; every
//! search paginates with its own cursor.

use super::discovery::*;
use crate::db::Db;
use crate::db::discovery::ParticipantRow;
use crate::gh::client::GhClient;
use crate::gh::discovery::{DiscoveredPr, Label, OrgDiscovery, PrState, Reviewer, SEARCH_QUERY};
use crate::gh::error::GhError;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Mutex;

const ORG: &str = "acme";
const Q_INV: &str = "is:pr is:open org:acme involves:@me";
const Q_RR: &str = "is:pr is:open org:acme review-requested:@me";
const Q_AU: &str = "is:pr is:open org:acme author:@me";
// A distinct page-2 cursor per search, so a cursor sent with the wrong
// search finds no page.
const C_INV: &str = "aW52OjI=";
const C_RR: &str = "cnI6Mg==";
const C_AU: &str = "YXU6Mg==";

const REPO_ID: &str = "R_kgDOAcMeWg";

/// A realistic PR node id for PR `n` of acme/widgets.
fn pr_id(n: u64) -> String {
    format!("PR_kwDOAcMeWs6Fh{n:04}")
}

fn user(l: &str) -> Reviewer {
    Reviewer::User { login: l.into() }
}

fn team(s: &str) -> Reviewer {
    Reviewer::Team {
        org: ORG.into(),
        slug: s.into(),
    }
}

fn dpr(n: u64, author: &str, reviewers: Vec<Reviewer>, labels: &[&str]) -> DiscoveredPr {
    DiscoveredPr {
        node_id: pr_id(n),
        repo_node_id: REPO_ID.into(),
        repo_owner: ORG.into(),
        repo_name: "widgets".into(),
        repo_archived: false,
        default_branch: None,
        number: n,
        title: format!("PR {n}"),
        url: format!("https://github.com/{ORG}/widgets/pull/{n}"),
        state: PrState::Open,
        is_draft: false,
        head_ref: None,
        base_ref: None,
        head_sha: None,
        review_decision: None,
        mergeable: None,
        merge_state_status: None,
        ci_state: None,
        additions: None,
        deletions: None,
        author: Some(author.into()),
        created_at: "2026-01-01T00:00:00Z".into(),
        updated_at: "2026-01-02T00:00:00Z".into(),
        labels: labels
            .iter()
            .map(|l| Label {
                name: l.to_string(),
                color: "ededed".into(),
            })
            .collect(),
        review_requests: reviewers,
    }
}

fn sorted_participants(ps: &[ParticipantRow]) -> Vec<String> {
    let mut v: Vec<String> = ps
        .iter()
        .map(|p| match p {
            ParticipantRow::User { login, role } => format!("{login}:{role:?}"),
            ParticipantRow::TeamReviewRequest { org, slug } => format!("{org}/{slug}:team"),
        })
        .collect();
    v.sort();
    v
}

// ---- wire-level fixture client ----

fn node(n: u64, author: &str, users: &[&str], teams: &[&str], labels: &[&str]) -> Value {
    let mut rr: Vec<Value> = users
        .iter()
        .map(|u| json!({"requestedReviewer": {"__typename": "User", "login": u}}))
        .collect();
    rr.extend(teams.iter().map(|t| {
        json!({"requestedReviewer":
            {"__typename": "Team", "slug": t, "organization": {"login": ORG}}})
    }));
    json!({
        "id": pr_id(n),
        "number": n,
        "title": format!("PR {n}"),
        "url": format!("https://github.com/{ORG}/widgets/pull/{n}"),
        "state": "OPEN",
        "isDraft": false,
        "createdAt": "2026-01-01T00:00:00Z",
        "updatedAt": "2026-01-02T00:00:00Z",
        "author": {"login": author},
        "repository": {"id": REPO_ID, "name": "widgets", "owner": {"login": ORG}},
        "labels": {"nodes": labels.iter().map(|l| json!({"name": l, "color": "ededed"})).collect::<Vec<_>>()},
        "reviewRequests": {"nodes": rr},
    })
}

fn page(nodes: Vec<Value>, next: Option<&str>) -> Value {
    json!({"data": {"search": {
        "pageInfo": {"hasNextPage": next.is_some(), "endCursor": next},
        "nodes": nodes,
    }}})
}

type Call = (String, Option<String>);

/// Serves pages keyed by (search string, cursor); anything else is an error,
/// so a cursor sent with the wrong search fails the org. Records each call.
struct Pages {
    pages: Vec<(&'static str, Option<&'static str>, Value)>,
    calls: Mutex<Vec<Call>>,
}

impl GhClient for Pages {
    async fn auth_status(&self) -> Result<String, GhError> {
        Err(GhError::Forbidden("unused".into()))
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        Err(GhError::Forbidden("unused".into()))
    }
    async fn graphql(&self, query: &str, vars: &[(&str, &str)]) -> Result<Value, GhError> {
        assert_eq!(query, SEARCH_QUERY);
        let get = |k: &str| {
            vars.iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| v.to_string())
        };
        let (q, after) = (get("q").unwrap(), get("after"));
        self.calls.lock().unwrap().push((q.clone(), after.clone()));
        self.pages
            .iter()
            .find(|(pq, pa, _)| *pq == q && pa.map(String::from) == after)
            .map(|(_, _, v)| Ok(v.clone()))
            .unwrap_or_else(|| Err(GhError::Parse(format!("no page for {q} {after:?}"))))
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        Err(GhError::Forbidden("unused".into()))
    }
    async fn my_teams(&self, _page: u32) -> Result<Value, GhError> {
        Err(GhError::Forbidden("unused".into()))
    }
}

/// Every search has two pages. #1 is on involves and review-requested with
/// different reviewers; #4 only review-requested finds; #2, #5, #6 sit only
/// on page 2 of involves, review-requested and author respectively.
fn all_paginating() -> Pages {
    Pages {
        pages: vec![
            (
                Q_INV,
                None,
                page(
                    vec![node(1, "alice", &["bob", "zed"], &[], &["bug"])],
                    Some(C_INV),
                ),
            ),
            (
                Q_INV,
                Some(C_INV),
                page(vec![node(2, "alice", &[], &[], &[])], None),
            ),
            (
                Q_RR,
                None,
                page(
                    vec![
                        node(1, "alice", &["bob", "carol"], &["core"], &["urgent"]),
                        node(4, "dave", &["me"], &[], &[]),
                    ],
                    Some(C_RR),
                ),
            ),
            (
                Q_RR,
                Some(C_RR),
                page(vec![node(5, "erin", &["me"], &[], &[])], None),
            ),
            (
                Q_AU,
                None,
                page(vec![node(3, "me", &[], &[], &[])], Some(C_AU)),
            ),
            (
                Q_AU,
                Some(C_AU),
                page(vec![node(6, "me", &[], &[], &[])], None),
            ),
        ],
        calls: Mutex::new(Vec::new()),
    }
}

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
    let dir = std::env::temp_dir().join(format!("octoloco-union-{tag}-{}", std::process::id()));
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

fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(f)
}

fn run(gh: &Pages, t: &TempDb) {
    let out = block_on(discover_enabled(gh, &t.db)).unwrap();
    assert_eq!(out.len(), 1);
    assert!(out[0].result.is_ok(), "{:?}", out[0].result);
}

fn stored_numbers(db: &Db) -> Vec<i64> {
    db.read(|c| {
        let mut s = c.prepare("SELECT number FROM pull_request ORDER BY number")?;
        let rows = s.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
    .unwrap()
}

fn stored_participants(db: &Db, n: i64) -> Vec<String> {
    db.read(|c| {
        let mut s = c.prepare(
            "SELECT pp.login || ':' || pp.role || ':' || pp.is_team FROM pr_participant pp
             JOIN pull_request p ON p.node_id = pp.pr_id WHERE p.number = ?1 ORDER BY 1",
        )?;
        let rows = s.query_map([n], |r| r.get(0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
    .unwrap()
}

// --- S6 clause 1 (#25): a PR found by several searches stores the union of their participant roles, whichever search came first ---

/// Three copies of PR #1 with different reviewers and labels, placed in the
/// three searches in every order: the merged row is always the union.
#[test]
fn union_of_roles_whichever_search_comes_first() {
    let a = dpr(1, "alice", vec![user("bob"), user("zed")], &["bug"]);
    let b = dpr(
        1,
        "alice",
        vec![user("bob"), user("carol"), team("core")],
        &["urgent"],
    );
    let c = dpr(1, "alice", vec![user("yan")], &[]);
    let want = [
        "acme/core:team",
        "alice:Author",
        "bob:ReviewRequested",
        "carol:ReviewRequested",
        "yan:ReviewRequested",
        "zed:ReviewRequested",
    ];
    let orders = [
        [&a, &b, &c],
        [&a, &c, &b],
        [&b, &a, &c],
        [&b, &c, &a],
        [&c, &a, &b],
        [&c, &b, &a],
    ];
    for [x, y, z] in orders {
        let d = OrgDiscovery {
            involves: vec![x.clone()],
            review_requested: vec![y.clone()],
            author: vec![z.clone()],
        };
        let batch = to_batch(&d).unwrap();
        assert_eq!(batch.prs.len(), 1);
        assert_eq!(batch.repos.len(), 1);
        let row = &batch.prs[0];
        assert_eq!(sorted_participants(&row.participants), want);
        // No duplicates either (bob is on two copies).
        assert_eq!(row.participants.len(), want.len());
        let mut labels: Vec<&str> = row.labels.iter().map(|l| l.name.as_str()).collect();
        labels.sort();
        assert_eq!(labels, ["bug", "urgent"]);
    }
}

/// The reviewer's case: a reviewer present only on the later copy is stored.
#[test]
fn reviewer_only_on_later_copy_is_stored() {
    let t = temp_db("later");
    run(&all_paginating(), &t);
    assert_eq!(
        stored_participants(&t.db, 1),
        [
            "acme/core:REVIEW_REQUESTED:1",
            "alice:AUTHOR:0",
            "bob:REVIEW_REQUESTED:0",
            "carol:REVIEW_REQUESTED:0",
            "zed:REVIEW_REQUESTED:0",
        ]
    );
}

/// The merge key is the PR's own node id: copies with the same number but
/// different node ids stay separate, and a blank id is refused, never
/// replaced by an invented one.
#[test]
fn merge_key_is_the_prs_own_node_id() {
    let a = dpr(1, "alice", vec![user("bob")], &[]);
    let mut other = dpr(1, "alice", vec![user("carol")], &[]);
    other.node_id = "PR_kwDOAcMeWs6FhZZZZ".into();
    let d = OrgDiscovery {
        involves: vec![a],
        review_requested: vec![other],
        author: vec![],
    };
    let batch = to_batch(&d).unwrap();
    let ids: Vec<&str> = batch.prs.iter().map(|p| p.node_id.as_str()).collect();
    assert_eq!(ids, [pr_id(1).as_str(), "PR_kwDOAcMeWs6FhZZZZ"]);
    assert_eq!(batch.repos.len(), 1);
    assert_eq!(batch.repos[0].node_id, REPO_ID);

    for blank in ["", "  "] {
        let mut p = dpr(1, "alice", vec![], &[]);
        p.node_id = blank.into();
        let d = OrgDiscovery {
            involves: vec![],
            review_requested: vec![p],
            author: vec![],
        };
        assert!(matches!(
            to_batch(&d),
            Err(OrgSyncError::MissingNodeId { .. })
        ));
    }
}

// --- S6 clause 2 (#25): a test fails if the review-requested search is ignored, using a PR only that search finds ---

#[test]
fn pr_only_review_requested_finds_is_stored() {
    let t = temp_db("rr");
    let gh = all_paginating();
    run(&gh, &t);
    let nums = stored_numbers(&t.db);
    // #4 (page 1) and #5 (page 2) appear in no other search.
    assert!(nums.contains(&4), "{nums:?}");
    assert!(nums.contains(&5), "{nums:?}");
    assert_eq!(
        stored_participants(&t.db, 4),
        ["dave:AUTHOR:0", "me:REVIEW_REQUESTED:0"]
    );
    assert!(gh.calls.lock().unwrap().iter().any(|(q, _)| q == Q_RR));
}

#[test]
fn to_batch_keeps_review_requested_only_pr() {
    let d = OrgDiscovery {
        involves: vec![dpr(1, "alice", vec![], &[])],
        review_requested: vec![dpr(4, "dave", vec![user("me")], &[])],
        author: vec![],
    };
    let batch = to_batch(&d).unwrap();
    let nums: Vec<i64> = batch.prs.iter().map(|p| p.number).collect();
    assert_eq!(nums, [1, 4]);
    assert_eq!(
        sorted_participants(&batch.prs[1].participants),
        ["dave:Author", "me:ReviewRequested"]
    );
}

// --- S6 clause 3 (#25): a test fails if a page-2 cursor is sent with the wrong search, with every search paginating ---

#[test]
fn every_search_sends_its_own_page_two_cursor() {
    let t = temp_db("cursor");
    let gh = all_paginating();
    run(&gh, &t);
    let calls = gh.calls.lock().unwrap().clone();
    let want: Vec<Call> = [
        (Q_INV, None),
        (Q_INV, Some(C_INV)),
        (Q_RR, None),
        (Q_RR, Some(C_RR)),
        (Q_AU, None),
        (Q_AU, Some(C_AU)),
    ]
    .into_iter()
    .map(|(q, c)| (q.to_string(), c.map(String::from)))
    .collect();
    assert_eq!(calls, want);
}

#[test]
fn page_two_of_every_search_is_stored() {
    let t = temp_db("p2");
    run(&all_paginating(), &t);
    // #2, #5, #6 sit only on page 2 of involves, review-requested, author.
    assert_eq!(stored_numbers(&t.db), [1, 2, 3, 4, 5, 6]);
}

#[test]
fn wrong_search_cursor_fails_the_org() {
    // Sanity of the fixture: page 2 of review-requested asked with the
    // involves cursor has no page, so such a bug cannot pass silently.
    let t = temp_db("wrong");
    let mut gh = all_paginating();
    for p in &mut gh.pages {
        if p.0 == Q_RR && p.1 == Some(C_RR) {
            p.1 = Some(C_INV);
        }
    }
    let out = block_on(discover_enabled(&gh, &t.db)).unwrap();
    assert!(matches!(
        out[0].result,
        Err(OrgSyncError::Gh(GhError::Parse(_)))
    ));
    assert!(stored_numbers(&t.db).is_empty());
}

#[test]
fn a_prs_branches_reach_the_row_that_is_stored() {
    let mut p = dpr(1, "alice", vec![], &[]);
    p.head_ref = Some("feature/retry".into());
    p.base_ref = Some("main".into());
    let d = OrgDiscovery {
        involves: vec![p],
        review_requested: vec![],
        author: vec![],
    };
    let batch = to_batch(&d).unwrap();
    assert_eq!(batch.prs[0].head_ref.as_deref(), Some("feature/retry"));
    assert_eq!(batch.prs[0].base_ref.as_deref(), Some("main"));
}

/// S11: a name the participant table refuses is left out, not the whole org.
#[test]
fn a_participant_with_an_unusual_name_does_not_stop_the_org() {
    let mut p = dpr(
        1,
        "alice",
        vec![user("-legacy_"), team("a.b"), user("bob")],
        &[],
    );
    p.repo_archived = true;
    p.default_branch = Some("trunk".into());
    let d = OrgDiscovery {
        involves: vec![p],
        review_requested: vec![],
        author: vec![],
    };
    let batch = to_batch(&d).unwrap();
    assert_eq!(
        sorted_participants(&batch.prs[0].participants),
        ["alice:Author", "bob:ReviewRequested"]
    );
    // The repo's own facts are stored, not reset.
    assert!(batch.repos[0].is_archived);
    assert_eq!(batch.repos[0].default_branch.as_deref(), Some("trunk"));
}
