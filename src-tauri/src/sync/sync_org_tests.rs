//! #29 (S6, S7): `sync_org` is the public, single implementation of one
//! org's pass (three searches, merge, upsert); `discover_enabled` is a loop
//! over it; a failed `sync_org` leaves that org's stored data untouched.

use super::discovery::*;
use crate::db::Db;
use crate::gh::client::GhClient;
use crate::gh::discovery::SEARCH_QUERY;
use crate::gh::error::GhError;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Mutex;

const ACME: EnabledOrgSpec = EnabledOrgSpec {
    id: 1,
    login: "acme",
    repo: "R_kgDOAcMeWg",
    pr_tag: "AcMe",
};
const BETA: EnabledOrgSpec = EnabledOrgSpec {
    id: 2,
    login: "beta",
    repo: "R_kgDOBeTaWg",
    pr_tag: "BeTa",
};

#[derive(Clone, Copy)]
struct EnabledOrgSpec {
    id: i64,
    login: &'static str,
    repo: &'static str,
    pr_tag: &'static str,
}

impl EnabledOrgSpec {
    /// The org as the sync module hands it out (enabled, id and login of
    /// one row); only `EnabledOrg::lookup` and `enabled_orgs` build one.
    fn enabled(&self, db: &Db) -> EnabledOrg {
        EnabledOrg::lookup(db, self.id, self.login)
            .unwrap()
            .unwrap()
    }
    fn q(&self, kind: &str) -> String {
        format!("is:pr is:open org:{} {kind}:@me", self.login)
    }
    fn pr_id(&self, n: u64) -> String {
        format!("PR_kwDO{}s6Fh{n:04}", self.pr_tag)
    }
}

const INV: &str = "involves";
const RR: &str = "review-requested";
const AU: &str = "author";
const C2: &str = "cGFnZToy";

/// One search hit. `v` is a version tag in the title so a later run that
/// rewrote the row is visible.
fn node(o: EnabledOrgSpec, n: u64, v: &str, author: &str, users: &[&str], teams: &[&str]) -> Value {
    let mut rr: Vec<Value> = users
        .iter()
        .map(|u| json!({"requestedReviewer": {"__typename": "User", "login": u}}))
        .collect();
    rr.extend(teams.iter().map(|t| {
        json!({"requestedReviewer":
            {"__typename": "Team", "slug": t, "organization": {"login": o.login}}})
    }));
    json!({
        "id": o.pr_id(n),
        "number": n,
        "title": format!("PR {n} {v}"),
        "url": format!("https://github.com/{}/widgets/pull/{n}", o.login),
        "state": "OPEN",
        "isDraft": false,
        "createdAt": "2026-01-01T00:00:00Z",
        "updatedAt": format!("2026-01-02T00:00:00Z{v}"),
        "author": {"login": author},
        "repository": {"id": o.repo, "name": "widgets", "owner": {"login": o.login}},
        "labels": {"nodes": [{"name": format!("l-{v}"), "color": "ededed"}]},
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
type Page = (String, Option<String>, Value);

/// Serves pages keyed by (search string, cursor); anything else is a gh
/// error. Records each call.
#[derive(Default)]
struct Pages {
    pages: Vec<Page>,
    calls: Mutex<Vec<Call>>,
}

impl Pages {
    fn with(orgs: Vec<Vec<Page>>) -> Self {
        Pages {
            pages: orgs.into_iter().flatten().collect(),
            calls: Mutex::new(Vec::new()),
        }
    }
    fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }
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
            .find(|(pq, pa, _)| *pq == q && *pa == after)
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

/// One org's three searches. involves paginates (#1 on page 1, #2 on page
/// 2); review-requested finds #1 again with other reviewers plus #3 that
/// only it finds; author finds #4. Distinct PRs: 4.
fn org_pages(o: EnabledOrgSpec, v: &str) -> Vec<Page> {
    vec![
        (
            o.q(INV),
            None,
            page(vec![node(o, 1, v, "alice", &["bob"], &[])], Some(C2)),
        ),
        (
            o.q(INV),
            Some(C2.into()),
            page(vec![node(o, 2, v, "alice", &[], &[])], None),
        ),
        (
            o.q(RR),
            None,
            page(
                vec![
                    node(o, 1, v, "alice", &["carol"], &["core"]),
                    node(o, 3, v, "dave", &["me"], &[]),
                ],
                None,
            ),
        ),
        (
            o.q(AU),
            None,
            page(vec![node(o, 4, v, "me", &[], &[])], None),
        ),
    ]
}

/// The calls one org's pass makes, in order.
fn org_calls(o: EnabledOrgSpec) -> Vec<Call> {
    vec![
        (o.q(INV), None),
        (o.q(INV), Some(C2.into())),
        (o.q(RR), None),
        (o.q(AU), None),
    ]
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
    let dir = std::env::temp_dir().join(format!("octoloco-syncorg-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("t.db")).unwrap();
    db.write(|c| {
        c.execute("INSERT INTO account (id, login) VALUES (1, 'me')", [])?;
        for o in [ACME, BETA] {
            c.execute(
                "INSERT INTO org (id, account_id, login, enabled) VALUES (?1, 1, ?2, 1)",
                rusqlite::params![o.id, o.login],
            )?;
        }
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

/// Everything stored for one org: repos, PRs (incl. fetch timestamps),
/// participants and labels, one line each, sorted.
fn org_rows(db: &Db, org_id: i64) -> Vec<String> {
    db.read(|c| {
        let mut out = Vec::new();
        for sql in [
            "SELECT 'repo ' || r.node_id || ' ' || r.full_name || ' ' || IFNULL(r.last_seen_at, '-')
             FROM repo r WHERE r.org_id = ?1",
            "SELECT 'pr ' || p.node_id || ' ' || p.number || ' ' || p.title || ' ' ||
                    p.remote_updated_at || ' ' || p.summary_fetched_at
             FROM pull_request p JOIN repo r ON r.id = p.repo_id WHERE r.org_id = ?1",
            "SELECT 'part ' || p.number || ' ' || pp.login || ' ' || pp.role || ' ' || pp.is_team
             FROM pr_participant pp JOIN pull_request p ON p.node_id = pp.pr_id
             JOIN repo r ON r.id = p.repo_id WHERE r.org_id = ?1",
            "SELECT 'label ' || p.number || ' ' || l.name
             FROM pr_label pl JOIN label l ON l.id = pl.label_id
             JOIN pull_request p ON p.node_id = pl.pr_id
             JOIN repo r ON r.id = p.repo_id WHERE r.org_id = ?1",
        ] {
            let mut s = c.prepare(sql)?;
            let rows = s.query_map([org_id], |r| r.get::<_, String>(0))?;
            for r in rows {
                out.push(r?);
            }
        }
        out.sort();
        Ok(out)
    })
    .unwrap()
}

/// Rows without the write-time timestamps, for comparing two databases.
fn org_rows_stable(db: &Db, org_id: i64) -> Vec<String> {
    db.read(|c| {
        let mut out = Vec::new();
        for sql in [
            "SELECT 'repo ' || r.node_id || ' ' || r.full_name FROM repo r WHERE r.org_id = ?1",
            "SELECT 'pr ' || p.node_id || ' ' || p.number || ' ' || p.title || ' ' || p.remote_updated_at
             FROM pull_request p JOIN repo r ON r.id = p.repo_id WHERE r.org_id = ?1",
            "SELECT 'part ' || p.number || ' ' || pp.login || ' ' || pp.role || ' ' || pp.is_team
             FROM pr_participant pp JOIN pull_request p ON p.node_id = pp.pr_id
             JOIN repo r ON r.id = p.repo_id WHERE r.org_id = ?1",
            "SELECT 'label ' || p.number || ' ' || l.name
             FROM pr_label pl JOIN label l ON l.id = pl.label_id
             JOIN pull_request p ON p.node_id = pl.pr_id
             JOIN repo r ON r.id = p.repo_id WHERE r.org_id = ?1",
        ] {
            let mut s = c.prepare(sql)?;
            let rows = s.query_map([org_id], |r| r.get::<_, String>(0))?;
            for r in rows {
                out.push(r?);
            }
        }
        out.sort();
        Ok(out)
    })
    .unwrap()
}

fn outcome_str(r: &Result<usize, OrgSyncError>) -> String {
    match r {
        Ok(n) => format!("ok {n}"),
        Err(e) => format!("err {e:?}"),
    }
}

// --- S6 clause 1 (#29): a public sync_org runs one org's three searches, merge and upsert and returns its outcome ---

/// sync_org on one org of two: exactly that org's three searches (with
/// pagination), merged (PR #1 from two searches stored once with the union
/// of participants), upserted, and the distinct PR count returned. The
/// other enabled org is neither searched nor written.
#[test]
fn sync_org_alone_runs_one_orgs_searches_merge_and_upsert() {
    let t = temp_db("alone");
    let gh = Pages::with(vec![org_pages(ACME, "v1"), org_pages(BETA, "v1")]);

    let got = block_on(sync_org(&gh, &t.db, &BETA.enabled(&t.db)));

    assert_eq!(outcome_str(&got), "ok 4");
    assert_eq!(gh.calls(), org_calls(BETA));
    assert!(org_rows(&t.db, ACME.id).is_empty());

    let rows = org_rows_stable(&t.db, BETA.id);
    let prs: Vec<&String> = rows.iter().filter(|r| r.starts_with("pr ")).collect();
    assert_eq!(prs.len(), 4, "{rows:?}");
    // #3 only review-requested finds; #4 only author finds; #2 is page 2.
    for n in 1..=4 {
        assert!(
            rows.iter()
                .any(|r| *r == format!("pr {} {n} PR {n} v1 2026-01-02T00:00:00Zv1", BETA.pr_id(n))),
            "#{n} missing: {rows:?}"
        );
    }
    let p1: Vec<&String> = rows.iter().filter(|r| r.starts_with("part 1 ")).collect();
    assert_eq!(
        p1,
        [
            "part 1 alice AUTHOR 0",
            "part 1 beta/core REVIEW_REQUESTED 1",
            "part 1 bob REVIEW_REQUESTED 0",
            "part 1 carol REVIEW_REQUESTED 0",
        ]
        .iter()
        .collect::<Vec<_>>(),
        "{rows:?}"
    );
    assert!(rows.contains(&format!("repo {} beta/widgets", BETA.repo)));
}

/// The returned outcome is the error when the org's pass fails, and the
/// count is that of the merged batch, not of raw search hits (5 hits here).
#[test]
fn sync_org_returns_the_orgs_outcome() {
    let t = temp_db("outcome");
    let gh = Pages::with(vec![org_pages(ACME, "v1")]);
    assert_eq!(
        outcome_str(&block_on(sync_org(&gh, &t.db, &ACME.enabled(&t.db)))),
        "ok 4"
    );
    let r = block_on(sync_org(&gh, &t.db, &BETA.enabled(&t.db)));
    assert!(
        matches!(r, Err(OrgSyncError::Gh(GhError::Parse(_)))),
        "{r:?}"
    );
}

// --- S6 clause 2 (#29): discover_enabled is built on sync_org so both paths share one implementation ---

/// On the same fixtures (acme succeeds, beta fails part way), discover_enabled
/// and a plain loop over enabled_orgs calling sync_org give identical
/// outcomes, identical gh calls and identical stored data.
#[test]
fn discover_enabled_equals_a_loop_over_sync_org() {
    let mut beta = org_pages(BETA, "v1");
    beta.retain(|p| p.0 != BETA.q(AU)); // beta's author search has no page
    let fixtures = || Pages::with(vec![org_pages(ACME, "v1"), beta.clone()]);

    let ta = temp_db("eq-a");
    let ga = fixtures();
    let a = block_on(discover_enabled(&ga, &ta.db)).unwrap();

    let tb = temp_db("eq-b");
    let gb = fixtures();
    let mut b = Vec::new();
    for org in enabled_orgs(&tb.db).unwrap() {
        let result = block_on(sync_org(&gb, &tb.db, &org));
        b.push((org, result));
    }

    let sa: Vec<(EnabledOrg, String)> = a
        .iter()
        .map(|o| (o.org.clone(), outcome_str(&o.result)))
        .collect();
    let sb: Vec<(EnabledOrg, String)> =
        b.iter().map(|(o, r)| (o.clone(), outcome_str(r))).collect();
    assert_eq!(sa, sb);
    assert_eq!(sa[0], (ACME.enabled(&ta.db), "ok 4".to_string()));
    assert!(sa[1].1.starts_with("err Gh(Parse("), "{sa:?}");

    assert_eq!(ga.calls(), gb.calls());
    let mut want = org_calls(ACME);
    want.extend(org_calls(BETA));
    assert_eq!(ga.calls(), want);

    for o in [ACME, BETA] {
        assert_eq!(org_rows_stable(&ta.db, o.id), org_rows_stable(&tb.db, o.id));
    }
    assert_eq!(org_rows_stable(&ta.db, ACME.id).len(), 1 + 4 + 8 + 4);
    assert!(org_rows(&ta.db, BETA.id).is_empty());
}

// --- S6 clause 2 (#32): discover_enabled goes through sync_org, shown by behaviour ---

/// discover_enabled enters sync_org once per enabled org, in id order, with
/// the org it reports; the probe sits inside sync_org, so an inlined or
/// renamed copy of the pass would leave it empty whatever the source says.
#[test]
fn clause2_discover_enabled_enters_sync_org_once_per_enabled_org() {
    let t = temp_db("trace");
    let gh = Pages::with(vec![org_pages(ACME, "v1"), org_pages(BETA, "v1")]);
    trace::take();
    let out = block_on(discover_enabled(&gh, &t.db)).unwrap();
    let reported: Vec<EnabledOrg> = out.iter().map(|o| o.org.clone()).collect();
    assert_eq!(trace::take(), reported);
    assert_eq!(reported, [ACME.enabled(&t.db), BETA.enabled(&t.db)]);
    // Disabled orgs never reach sync_org.
    t.db.write(|c| Ok(c.execute("UPDATE org SET enabled = 0 WHERE id = 1", [])?))
        .unwrap();
    block_on(discover_enabled(&gh, &t.db)).unwrap();
    assert_eq!(trace::take(), [BETA.enabled(&t.db)]);
}

// --- S6 clause 3 (#29): a failure in sync_org leaves that org's data untouched ---

/// Seeds acme and beta with v1, then reruns acme with v2 data that fails
/// in `break_it`. Acme's stored rows (incl. fetch timestamps) and beta's are
/// byte-for-byte unchanged.
fn assert_failure_leaves_data(tag: &str, break_it: impl FnOnce(&mut Vec<Page>, &Db)) {
    let t = temp_db(tag);
    let seed = Pages::with(vec![org_pages(ACME, "v1"), org_pages(BETA, "v1")]);
    for o in [ACME, BETA] {
        assert_eq!(
            outcome_str(&block_on(sync_org(&seed, &t.db, &o.enabled(&t.db)))),
            "ok 4"
        );
    }
    let before_a = org_rows(&t.db, ACME.id);
    let before_b = org_rows(&t.db, BETA.id);
    assert_eq!(before_a.len(), 1 + 4 + 8 + 4);

    // The timestamps are second-resolution: wait so a rewrite would show.
    std::thread::sleep(std::time::Duration::from_millis(1100));

    let mut v2 = org_pages(ACME, "v2");
    break_it(&mut v2, &t.db);
    let gh = Pages::with(vec![v2]);
    let r = block_on(sync_org(&gh, &t.db, &ACME.enabled(&t.db)));
    assert!(r.is_err(), "{tag}: expected failure, got {r:?}");

    assert_eq!(org_rows(&t.db, ACME.id), before_a, "{tag}: acme changed");
    assert_eq!(org_rows(&t.db, BETA.id), before_b, "{tag}: beta changed");
}

#[test]
fn gh_failure_on_a_later_search_leaves_org_untouched() {
    // involves and review-requested succeed with new data; author fails.
    assert_failure_leaves_data("gh", |p, _| p.retain(|x| x.0 != ACME.q(AU)));
}

#[test]
fn missing_node_id_leaves_org_untouched() {
    assert_failure_leaves_data("nodeid", |p, _| {
        let au = p.iter_mut().find(|x| x.0 == ACME.q(AU)).unwrap();
        au.2["data"]["search"]["nodes"][0]["id"] = json!("");
    });
}

#[test]
fn db_failure_mid_batch_leaves_org_untouched() {
    // The last PR of the batch (a new #99 from author) aborts its insert,
    // after the repo and #1..#4 were already rewritten in the transaction.
    assert_failure_leaves_data("db", |p, db| {
        let au = p.iter_mut().find(|x| x.0 == ACME.q(AU)).unwrap();
        au.2 = page(
            vec![
                node(ACME, 4, "v2", "me", &[], &[]),
                node(ACME, 99, "v2", "me", &[], &[]),
            ],
            None,
        );
        db.write(|c| {
            c.execute_batch(
                "CREATE TRIGGER boom BEFORE INSERT ON pull_request WHEN NEW.number = 99
                 BEGIN SELECT RAISE(ABORT, 'boom'); END;",
            )?;
            Ok(())
        })
        .unwrap();
    });
}

/// Control: the same v2 rerun without a failure does change acme's rows,
/// so the untouched checks above are not vacuous.
#[test]
fn successful_rerun_does_rewrite_the_org() {
    let t = temp_db("control");
    let seed = Pages::with(vec![org_pages(ACME, "v1")]);
    block_on(sync_org(&seed, &t.db, &ACME.enabled(&t.db))).unwrap();
    let before = org_rows(&t.db, ACME.id);
    let gh = Pages::with(vec![org_pages(ACME, "v2")]);
    assert_eq!(
        outcome_str(&block_on(sync_org(&gh, &t.db, &ACME.enabled(&t.db)))),
        "ok 4"
    );
    let after = org_rows(&t.db, ACME.id);
    assert_ne!(after, before);
    assert!(after.iter().any(|r| r.contains("PR 1 v2")), "{after:?}");
}

// --- S6 clause 1 (#32): a successful sync_org leaves every other org's rows byte-identical ---

/// Orgs whose logins resemble acme's, so a filter by login prefix, `LIKE`
/// or a sloppy join would reach them.
const ACME2: EnabledOrgSpec = EnabledOrgSpec {
    id: 3,
    login: "acme2",
    repo: "R_kgDOAcMe2Wg",
    pr_tag: "AcMe2",
};
const ACME_CORP: EnabledOrgSpec = EnabledOrgSpec {
    id: 4,
    login: "acme-corp",
    repo: "R_kgDOAcMeCoWg",
    pr_tag: "AcMeCo",
};
const ACM: EnabledOrgSpec = EnabledOrgSpec {
    id: 5,
    login: "acm",
    repo: "R_kgDOAcMWg",
    pr_tag: "AcMx",
};
/// Synced once, then disabled: its stored rows must survive too.
const ACME_OLD: EnabledOrgSpec = EnabledOrgSpec {
    id: 6,
    login: "acme-old",
    repo: "R_kgDOAcMeOldWg",
    pr_tag: "AcMeOld",
};

/// The org that owns a row of `table`, as an SQL expression over alias
/// `t`, from the row's own `org_id`, `repo_id` or `pr_id`; `None` for tables
/// that belong to no org (kept whole in the snapshot).
fn owner_expr(table: &str, cols: &[String]) -> Option<String> {
    let has = |c: &str| cols.iter().any(|x| x == c);
    if table == "org" {
        Some("t.id".into())
    } else if has("org_id") {
        Some("t.org_id".into())
    } else if has("repo_id") {
        Some("(SELECT r.org_id FROM repo r WHERE r.id = t.repo_id)".into())
    } else if has("pr_id") {
        Some(
            "(SELECT r.org_id FROM pull_request p JOIN repo r ON r.id = p.repo_id
              WHERE p.node_id = t.pr_id)"
                .into(),
        )
    } else {
        None
    }
}

/// Every row of every table in the database, except the rows owned by
/// `synced` (see `owner_expr`), with its rowid and every column as stored
/// (typed SQLite value), keyed by table. Tables are read from
/// `sqlite_master`, so a table added later is covered without a change
/// here. A row of another org that is rewritten, deleted, moved to
/// `synced` or added shows as a difference.
fn all_rows_but(db: &Db, synced: i64) -> std::collections::BTreeMap<String, Vec<String>> {
    db.read(|c| {
        let tables: Vec<String> = c
            .prepare(
                "SELECT name FROM sqlite_master
                 WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
            )?
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        let mut out = std::collections::BTreeMap::new();
        for t in tables {
            let cols: Vec<String> = c
                .prepare(&format!("SELECT name FROM pragma_table_info('{t}')"))?
                .query_map([], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            let filter = match owner_expr(&t, &cols) {
                Some(e) => format!("WHERE ({e}) IS NOT ?1"),
                None => "WHERE ?1 IS NOT NULL".into(),
            };
            let sql = format!("SELECT t.rowid, t.* FROM \"{t}\" t {filter} ORDER BY t.rowid");
            let mut s = c.prepare(&sql)?;
            let n = s.column_count();
            let rows: Vec<String> = s
                .query_map([synced], |r| {
                    let mut line = String::new();
                    for i in 0..n {
                        let v: rusqlite::types::Value = r.get(i)?;
                        let name = if i == 0 { "rowid" } else { &cols[i - 1] };
                        line.push_str(&format!("{name}={v:?} "));
                    }
                    Ok(line)
                })?
                .collect::<Result<_, _>>()?;
            out.insert(t, rows);
        }
        Ok(out)
    })
    .unwrap()
}

/// Table by table, the rows before and after are identical; on a
/// difference names the table and the first rows that differ.
fn assert_same(
    before: &std::collections::BTreeMap<String, Vec<String>>,
    after: &std::collections::BTreeMap<String, Vec<String>>,
    tag: &str,
) {
    assert_eq!(
        before.keys().collect::<Vec<_>>(),
        after.keys().collect::<Vec<_>>(),
        "{tag}: tables"
    );
    for (table, rows) in before {
        let now = &after[table];
        if rows != now {
            let gone: Vec<&String> = rows.iter().filter(|r| !now.contains(r)).collect();
            let new: Vec<&String> = now.iter().filter(|r| !rows.contains(r)).collect();
            panic!(
                "{tag}: another org's rows in {table} changed ({} -> {} rows)\n\
                 before: {gone:?}\nafter: {new:?}",
                rows.len(),
                now.len()
            );
        }
    }
}

/// Gives every stored PR and repo rows in each table that hangs off them
/// (local state, derived state, reviews, threads, comments, checks, events,
/// worktrees, workspaces) and the org-less tables a row each, so the
/// snapshot covers every kind of row another org can have.
fn seed_children(db: &Db) {
    db.write(|c| {
        c.execute_batch(
            "INSERT INTO pr_local_state (pr_id, disposition, pinned, done_at, handled_until,
                                         last_viewed_at, last_viewed_sha, note)
               SELECT node_id, 'DONE', 1, '2026-01-03T00:00:00Z', '2026-01-03T00:00:00Z',
                      '2026-01-03T00:00:00Z', 'abc', 'n ' || node_id FROM pull_request;
             INSERT INTO pr_derived (pr_id, my_role, bucket, reason, reasons_json, urgency,
                                     is_stale, computed_at)
               SELECT node_id, 'AUTHOR', 'WAITING', 'DRAFT', '[\"DRAFT\"]', 3, 1,
                      '2026-01-03T00:00:00Z' FROM pull_request;
             INSERT INTO review (id, pr_id, author_login, state, commit_sha, submitted_at)
               SELECT 'RV_' || node_id, node_id, 'bob', 'APPROVED', 'abc',
                      '2026-01-03T00:00:00Z' FROM pull_request;
             INSERT INTO review_thread (id, pr_id, path, line, root_author_login, comment_count)
               SELECT 'RT_' || node_id, node_id, 'a.rs', 7, 'bob', 1 FROM pull_request;
             INSERT INTO comment (id, pr_id, thread_id, author_login, body_preview, created_at)
               SELECT 'IC_' || node_id, node_id, 'RT_' || node_id, 'bob', 'hi',
                      '2026-01-03T00:00:00Z' FROM pull_request;
             INSERT INTO check_run (id, pr_id, head_sha, name, status, conclusion)
               SELECT 'CR_' || node_id, node_id, 'abc', 'ci', 'COMPLETED', 'SUCCESS'
               FROM pull_request;
             INSERT INTO pr_event (id, pr_id, kind, actor_login, occurred_at)
               SELECT 'EV_' || node_id, node_id, 'COMMENT', 'bob', '2026-01-03T00:00:00Z'
               FROM pull_request;
             INSERT INTO worktree (repo_id, pr_id, path, branch, created_at)
               SELECT repo_id, node_id, '/wt/' || node_id, 'b', '2026-01-03T00:00:00Z'
               FROM pull_request;
             INSERT INTO workspace (id, name) VALUES (1, 'ws');
             INSERT INTO workspace_repo (workspace_id, repo_id) SELECT 1, id FROM repo;
             UPDATE repo SET default_branch = 'main', local_path = '/src/' || full_name;
             INSERT INTO my_team (org_login, team_slug, refreshed_at)
               SELECT login, 'core', '2026-01-03T00:00:00Z' FROM org;
             INSERT INTO sync_state (scope, last_success) VALUES ('search:beta', 'x');
             INSERT INTO setting (key, value) VALUES ('stale_days', '7');",
        )?;
        Ok(())
    })
    .unwrap();
}

/// Six orgs (acme, beta, and acme2 / acme-corp / acm / a disabled acme-old
/// with look-alike logins), all synced and given child rows in every table.
/// Then acme is synced again and again (new data, the same data, a gh
/// failure, a missing node id): after each run every other org's rows, in
/// every table, with rowid and every column, are byte-identical to before,
/// while acme's own rows did change. Last, each other enabled org is synced
/// in turn and checked the same way, so acme is a bystander too.
#[test]
fn clause1_successful_sync_org_leaves_other_orgs_rows_byte_identical() {
    let t = temp_db("others");
    let extra = [ACME2, ACME_CORP, ACM, ACME_OLD];
    t.db.write(|c| {
        for o in extra {
            c.execute(
                "INSERT INTO org (id, account_id, login, enabled) VALUES (?1, 1, ?2, 1)",
                rusqlite::params![o.id, o.login],
            )?;
        }
        Ok(())
    })
    .unwrap();
    let all = [ACME, BETA, ACME2, ACME_CORP, ACM, ACME_OLD];
    let seed = Pages::with(all.iter().map(|o| org_pages(*o, "v1")).collect());
    for o in all {
        assert_eq!(
            outcome_str(&block_on(sync_org(&seed, &t.db, &o.enabled(&t.db)))),
            "ok 4"
        );
    }
    seed_children(&t.db);
    t.db.write(|c| Ok(c.execute("UPDATE org SET enabled = 0 WHERE id = ?1", [ACME_OLD.id])?))
        .unwrap();

    let others = all_rows_but(&t.db, ACME.id);
    // The snapshot holds every other org's rows in every org-owned table.
    for (table, per_org) in [
        ("org", 1),
        ("repo", 1),
        ("pull_request", 4),
        ("pr_participant", 8),
        ("label", 1),
        ("pr_label", 4),
        ("pr_local_state", 4),
        ("pr_derived", 4),
        ("review", 4),
        ("review_thread", 4),
        ("comment", 4),
        ("check_run", 4),
        ("pr_event", 4),
        ("worktree", 4),
        ("workspace_repo", 1),
    ] {
        assert_eq!(
            others[table].len(),
            per_org * 5,
            "{table}: {:?}",
            others[table]
        );
    }
    for global in ["account", "my_team", "sync_state", "setting", "workspace"] {
        assert!(!others[global].is_empty(), "{global}");
    }
    let acme_v1 = org_rows(&t.db, ACME.id);

    // The timestamps are second-resolution: wait so a rewrite would show.
    std::thread::sleep(std::time::Duration::from_millis(1100));

    let runs: [(&str, Vec<Page>, bool); 5] = [
        ("v2", org_pages(ACME, "v2"), true),
        ("v2 again", org_pages(ACME, "v2"), true),
        ("v3", org_pages(ACME, "v3"), true),
        (
            "gh failure",
            {
                let mut p = org_pages(ACME, "v4");
                p.retain(|x| x.0 != ACME.q(AU));
                p
            },
            false,
        ),
        (
            "missing node id",
            {
                let mut p = org_pages(ACME, "v5");
                let au = p.iter_mut().find(|x| x.0 == ACME.q(AU)).unwrap();
                au.2["data"]["search"]["nodes"][0]["id"] = json!("");
                p
            },
            false,
        ),
    ];
    for (tag, pages, ok) in runs {
        let r = block_on(sync_org(
            &Pages::with(vec![pages]),
            &t.db,
            &ACME.enabled(&t.db),
        ));
        assert_eq!(r.is_ok(), ok, "{tag}: {r:?}");
        assert_same(&others, &all_rows_but(&t.db, ACME.id), tag);
    }
    let acme_now = org_rows(&t.db, ACME.id);
    assert_ne!(acme_now, acme_v1, "acme was not rewritten");
    assert!(
        acme_now.iter().any(|r| r.contains("PR 1 v3")),
        "{acme_now:?}"
    );

    // Each other enabled org as the synced one; acme is now a bystander.
    for o in [BETA, ACME2, ACME_CORP, ACM] {
        let before = all_rows_but(&t.db, o.id);
        let gh = Pages::with(vec![org_pages(o, "v9")]);
        assert_eq!(
            outcome_str(&block_on(sync_org(&gh, &t.db, &o.enabled(&t.db)))),
            "ok 4"
        );
        assert_same(
            &before,
            &all_rows_but(&t.db, o.id),
            &format!("syncing {}", o.login),
        );
        assert!(
            org_rows(&t.db, o.id).iter().any(|r| r.contains("PR 1 v9")),
            "{} was not rewritten",
            o.login
        );
    }
}

// --- I7: the status fields reach the stored row and the derived reasons ---

/// My own PR #4 with the given head commit, merge state and check rollup.
fn status_pages(head: &str, mergeable: &str, ci: &str) -> Pages {
    let mut n = node(ACME, 4, "v1", "me", &[], &[]);
    let fields = json!({
        "headRefOid": head,
        "reviewDecision": "CHANGES_REQUESTED",
        "mergeable": mergeable,
        "mergeStateStatus": "BLOCKED",
        "additions": 12,
        "deletions": 3,
        "commits": {"nodes": [{"commit": {"statusCheckRollup": {"state": ci}}}]},
    });
    for (k, v) in fields.as_object().unwrap() {
        n[k] = v.clone();
    }
    Pages::with(vec![vec![
        (ACME.q(INV), None, page(vec![], None)),
        (ACME.q(RR), None, page(vec![], None)),
        (ACME.q(AU), None, page(vec![n], None)),
    ]])
}

#[test]
fn sync_org_stores_the_status_fields_and_rederives_detailed_prs() {
    let t = temp_db("status");
    let sync = |head: &str, mergeable: &str, ci: &str| {
        let gh = status_pages(head, mergeable, ci);
        block_on(sync_org(&gh, &t.db, &ACME.enabled(&t.db))).unwrap();
    };
    let text = |sql: &str| -> Option<String> {
        t.db.read(|c| Ok(c.query_row(sql, [], |r| r.get(0))?))
            .unwrap()
    };
    let row = "SELECT head_sha || ' ' || review_decision || ' ' || IFNULL(mergeable, '-') || ' ' ||
                      ci_state || ' +' || additions || ' -' || deletions FROM pull_request";
    let reasons = "SELECT (SELECT reasons_json FROM pr_derived)";

    sync("AAAA", "CONFLICTING", "SUCCESS");
    assert_eq!(
        text(row).as_deref(),
        Some("aaaa CHANGES_REQUESTED CONFLICTING SUCCESS +12 -3")
    );
    assert_eq!(
        text(reasons),
        None,
        "no detail yet: derived with the detail"
    );

    t.db.write(|c| {
        c.execute(
            "UPDATE pull_request SET detail_fetched_at = '2026-01-03T00:00:00Z'",
            [],
        )?;
        Ok(())
    })
    .unwrap();
    // CI turns red with the same `updatedAt`; GitHub has no merge answer yet.
    sync("AAAA", "UNKNOWN", "FAILURE");
    let got = text(reasons).unwrap();
    for code in ["CHANGES_REQUESTED", "CI_FAILING", "MERGE_CONFLICT"] {
        assert!(got.contains(code), "{code} missing from {got}");
    }

    // A new head: the old merge answer no longer applies.
    sync("BBBB", "UNKNOWN", "PENDING");
    assert_eq!(
        text(row).as_deref(),
        Some("bbbb CHANGES_REQUESTED - PENDING +12 -3")
    );
}
