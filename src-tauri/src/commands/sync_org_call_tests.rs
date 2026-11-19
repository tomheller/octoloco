//! Tests for #31 (S6, S7): `GhOrgSyncer` runs one org by calling
//! `sync::discovery::sync_org`; nothing in the app lane re-implements its
//! three steps; per-org events and `sync_state` rows are unchanged.
//!
//! Every check here is behavioural: a scripted gh client drives both
//! `GhOrgSyncer` and `sync_org` directly, on twin databases, and the two
//! must agree on result, gh calls made and rows stored.

use super::*;
use crate::gh::discovery::SEARCH_QUERY;
use crate::sync::discovery::{enabled_orgs, sync_org};
use serde::Serialize;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::sync::Mutex;
use tauri_specta::Event;

// ---------------------------------------------------------------- fixtures

const ACME: (i64, &str, &str) = (1, "acme", "AcMe");
const BETA: (i64, &str, &str) = (2, "beta", "BeTa");
const C2: &str = "cGFnZToy";

type Org = (i64, &'static str, &'static str);
type Call = (String, Option<String>);

fn q(o: Org, kind: &str) -> String {
    format!("is:pr is:open org:{} {kind}:@me", o.1)
}

/// An org as the sync lane hands it out (S5, #55: never built here).
type Seeded = EnabledOrg;

/// The `EnabledOrg` for `o`, as `enabled_orgs` returns it from `db`'s
/// seeded org rows (enabled = 1, id and login from `o`). Nothing here
/// builds the type itself; the match reads only its Debug form, so it
/// holds once the type's fields are sealed.
fn enabled(db: &Db, o: Org) -> Seeded {
    let (id, login) = (format!("id: {},", o.0), format!("login: {:?}", o.1));
    let all = enabled_orgs(db).expect("enabled_orgs reads the seeded org rows");
    let mut hits = all.into_iter().filter(|e| {
        let d = format!("{e:?}");
        d.contains(&id) && d.contains(&login)
    });
    let org = hits
        .next()
        .unwrap_or_else(|| panic!("org {} ({}) is not an enabled org row", o.0, o.1));
    assert!(hits.next().is_none(), "org {} matched twice", o.0);
    org
}

/// One search hit; `id` empty makes a hit without a node id.
fn hit(o: Org, n: u64, id: &str, reviewers: &[&str]) -> Value {
    let rr: Vec<Value> = reviewers
        .iter()
        .map(|u| json!({"requestedReviewer": {"__typename": "User", "login": u}}))
        .collect();
    json!({
        "id": id,
        "number": n,
        "title": format!("PR {n}"),
        "url": format!("https://github.com/{}/w/pull/{n}", o.1),
        "state": "OPEN",
        "isDraft": false,
        "createdAt": "2026-01-01T00:00:00Z",
        "updatedAt": "2026-01-02T00:00:00Z",
        "author": {"login": "alice"},
        "repository": {"id": format!("R_{}", o.2), "name": "w", "owner": {"login": o.1}},
        "labels": {"nodes": [{"name": "bug", "color": "ededed"}]},
        "reviewRequests": {"nodes": rr},
    })
}

fn pr_id(o: Org, n: u64) -> String {
    format!("PR_{}{n:04}", o.2)
}

fn page(nodes: Vec<Value>, next: Option<&str>) -> Value {
    json!({"data": {"search": {
        "pageInfo": {"hasNextPage": next.is_some(), "endCursor": next},
        "nodes": nodes,
    }}})
}

/// How one org's searches behave in the scripted client.
#[derive(Clone)]
enum Fault {
    /// All three searches answer: five hits, four distinct PRs.
    None,
    /// The second involves page fails with this gh error.
    Gh(GhError),
    /// review-requested returns a hit with a blank node id (sync_org's
    /// parser rejects it before anything is written).
    BlankNode,
}

type Answer = (String, Option<String>, Result<Value, GhError>);

/// One org's scripted answers: involves paginates (#1, then #2), review-
/// requested finds #1 again plus #3, author finds #4.
fn org_answers(o: Org, fault: &Fault) -> Vec<Answer> {
    let p2 = match fault {
        Fault::Gh(e) => Err(e.clone()),
        _ => Ok(page(vec![hit(o, 2, &pr_id(o, 2), &[])], None)),
    };
    let rr3 = match fault {
        Fault::BlankNode => "",
        _ => &pr_id(o, 3),
    };
    vec![
        (
            q(o, "involves"),
            None,
            Ok(page(vec![hit(o, 1, &pr_id(o, 1), &["bob"])], Some(C2))),
        ),
        (q(o, "involves"), Some(C2.into()), p2),
        (
            q(o, "review-requested"),
            None,
            Ok(page(
                vec![hit(o, 1, &pr_id(o, 1), &["carol"]), hit(o, 3, rr3, &["me"])],
                None,
            )),
        ),
        (
            q(o, "author"),
            None,
            Ok(page(vec![hit(o, 4, &pr_id(o, 4), &[])], None)),
        ),
    ]
}

/// A gh client that answers the discovery search from a script and
/// records every call. Unscripted calls are a parse error.
struct Script {
    answers: Vec<Answer>,
    calls: Mutex<Vec<Call>>,
}

fn script(orgs: &[(Org, Fault)]) -> Script {
    Script {
        answers: orgs.iter().flat_map(|(o, f)| org_answers(*o, f)).collect(),
        calls: Mutex::new(Vec::new()),
    }
}

impl Script {
    fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }
}

impl GhClient for Script {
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
        self.answers
            .iter()
            .find(|(aq, aa, _)| *aq == q && *aa == after)
            .map(|(_, _, r)| r.clone())
            .unwrap_or_else(|| Err(GhError::Parse(format!("unscripted {q} {after:?}"))))
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        Err(GhError::Forbidden("unused".into()))
    }
    async fn my_teams(&self, _page: u32) -> Result<Value, GhError> {
        Err(GhError::Forbidden("unused".into()))
    }
}

struct TempDb {
    db: Db,
    dir: std::path::PathBuf,
}

impl Drop for TempDb {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn temp_db(tag: &str) -> TempDb {
    let dir = std::env::temp_dir().join(format!("octoloco-a31-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("t.db")).unwrap();
    db.write(|c| {
        c.execute("INSERT INTO account (id, login) VALUES (1, 'me')", [])?;
        for o in [ACME, BETA] {
            c.execute(
                "INSERT INTO org (id, account_id, login, enabled) VALUES (?1, 1, ?2, 1)",
                rusqlite::params![o.0, o.1],
            )?;
        }
        Ok(())
    })
    .unwrap();
    TempDb { db, dir }
}

/// Makes every later discovery write fail: the label table is gone.
fn break_writes(db: &Db) {
    db.write(|c| {
        c.execute_batch("ALTER TABLE label RENAME TO label_gone")?;
        Ok(())
    })
    .unwrap();
}

fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(f)
}

/// Everything discovery stores, minus write-time clocks, one line each.
fn stored(db: &Db) -> Vec<String> {
    db.read(|c| {
        let mut out = Vec::new();
        for sql in [
            "SELECT 'repo ' || org_id || ' ' || node_id || ' ' || full_name FROM repo",
            "SELECT 'pr ' || node_id || ' ' || number || ' ' || title FROM pull_request",
            "SELECT 'part ' || pr_id || ' ' || login || ' ' || role || ' ' || is_team
             FROM pr_participant",
            "SELECT 'label ' || pl.pr_id || ' ' || l.name
             FROM pr_label pl JOIN label l ON l.id = pl.label_id",
        ] {
            let mut s = c.prepare(sql)?;
            for r in s.query_map([], |r| r.get::<_, String>(0))? {
                out.push(r?);
            }
        }
        out.sort();
        Ok(out)
    })
    .unwrap_or_else(|e| vec![format!("unreadable: {e}")])
}

/// What one org's pass produced: result, gh calls, rows stored.
type Pass = (String, Vec<Call>, Vec<String>);

/// Runs one org through `GhOrgSyncer` (app lane) and through `sync_org`
/// (sync lane) on twin databases with identical scripts.
fn both(tag: &str, org: Org, fault: Fault, prior: Option<Fault>, broken: bool) -> (Pass, Pass) {
    let run = |side: &str, via_app: bool| -> Pass {
        let t = temp_db(&format!("{tag}-{side}"));
        if let Some(p) = &prior {
            let warm = script(&[(org, p.clone())]);
            block_on(sync_org(&warm, &t.db, &enabled(&t.db, org))).unwrap();
        }
        if broken {
            break_writes(&t.db);
        }
        let s = script(&[(org, fault.clone())]);
        let (result, calls) = if via_app {
            let app = GhOrgSyncer(s);
            let r = block_on(OrgSyncer::sync_org(&app, &t.db, &enabled(&t.db, org)));
            (r, app.0.calls())
        } else {
            let r = block_on(sync_org(&s, &t.db, &enabled(&t.db, org)));
            (r, s.calls())
        };
        (format!("{result:?}"), calls, stored(&t.db))
    };
    (run("app", true), run("lib", false))
}

fn faults() -> Vec<(&'static str, Fault, Option<Fault>, bool)> {
    vec![
        ("ok", Fault::None, None, false),
        ("ok-rerun", Fault::None, Some(Fault::None), false),
        (
            "graphql",
            Fault::Gh(GhError::GraphQl(vec!["x".into()])),
            None,
            false,
        ),
        (
            "network",
            Fault::Gh(GhError::Network("x".into())),
            Some(Fault::None),
            false,
        ),
        (
            "ratelimit",
            Fault::Gh(GhError::RateLimited { reset: 9 }),
            None,
            false,
        ),
        ("missing", Fault::BlankNode, Some(Fault::None), false),
        ("db", Fault::None, Some(Fault::None), true),
    ]
}

// --- S6 clause 1 (#31): GhOrgSyncer calls sync_org; no copy of its three steps is left in the app lane ---

/// On every path (success, re-run, each gh failure, blank node id, DB
/// failure) GhOrgSyncer is observationally sync_org: same result value,
/// same gh calls in the same order, same rows stored.
#[test]
fn s6_gh_org_syncer_is_sync_org_on_every_path() {
    for (tag, fault, prior, broken) in faults() {
        let (app, lib) = both(&format!("eq-{tag}"), ACME, fault, prior, broken);
        assert_eq!(app, lib, "GhOrgSyncer diverged from sync_org on {tag}");
    }
}

/// sync_org's own contract holds through GhOrgSyncer, which a hand-made
/// copy drifts from: the count is distinct PRs (4), not hits (5); all
/// three searches run, paginated, before anything is written.
#[test]
fn s6_gh_org_syncer_returns_sync_orgs_distinct_count_and_calls() {
    let ((result, calls, rows), _) = both("contract", ACME, Fault::None, None, false);
    assert_eq!(result, "Ok(4)");
    assert_eq!(
        calls,
        vec![
            (q(ACME, "involves"), None),
            (q(ACME, "involves"), Some(C2.to_string())),
            (q(ACME, "review-requested"), None),
            (q(ACME, "author"), None),
        ]
    );
    let prs: Vec<_> = rows.iter().filter(|r| r.starts_with("pr ")).collect();
    assert_eq!(prs.len(), 4, "{rows:?}");
    // Participants from both searches of #1 are merged (S7).
    let p1 = pr_id(ACME, 1);
    for who in ["bob", "carol"] {
        assert!(
            rows.iter()
                .any(|r| r.starts_with(&format!("part {p1} {who} "))),
            "{who} missing on #1: {rows:?}"
        );
    }
}

/// A failure anywhere in sync_org's pass (late gh page, bad node id, DB
/// write) leaves the org's previous rows exactly as they were, through
/// GhOrgSyncer as through sync_org: nothing is written half-way.
#[test]
fn s6_gh_org_syncer_failure_leaves_prior_rows_untouched() {
    let (warm, _) = both("warm", ACME, Fault::None, None, false);
    for (tag, fault, broken) in [
        ("late-gh", Fault::Gh(GhError::Network("x".into())), false),
        ("missing", Fault::BlankNode, false),
        ("db", Fault::None, true),
    ] {
        let ((result, _, rows), _) = both(
            &format!("keep-{tag}"),
            ACME,
            fault,
            Some(Fault::None),
            broken,
        );
        assert!(result.starts_with("Err("), "{tag}: {result}");
        if !broken {
            assert_eq!(rows, warm.2, "{tag} changed stored rows");
        }
    }
}

// --- S6 clause 2 (#31): a change of sync_org behaviour in a test double shows up in the app lane's per-org outcome ---

#[derive(Default)]
struct Recorder {
    seen: RefCell<Vec<(String, Value)>>,
}

impl EventSink for Recorder {
    fn emit<E: Event + Serialize + Clone>(&self, event: &E) {
        self.seen
            .borrow_mut()
            .push((E::NAME.to_string(), serde_json::to_value(event).unwrap()));
    }
}

/// Deterministic clock starting after `from`: T{from+1}, T{from+2}, ...
fn ticker(from: u32) -> impl Fn() -> String {
    let n = Cell::new(from);
    move || {
        n.set(n.get() + 1);
        format!("T{:02}", n.get())
    }
}

/// For each behaviour of the double, beta's outcome in the app lane's run
/// (done.orgs, progress event) is exactly what sync_org itself returns for
/// the same double, mapped to its code; acme, unchanged, stays Ok(4).
#[test]
fn s6_double_behaviour_change_shows_in_per_org_outcome() {
    let table = [
        (Fault::None, None),
        (
            Fault::Gh(GhError::GraphQl(vec!["x".into()])),
            Some(SyncErrorCode::GraphQl),
        ),
        (
            Fault::Gh(GhError::Network("x".into())),
            Some(SyncErrorCode::Network),
        ),
        (
            Fault::Gh(GhError::RateLimited { reset: 1 }),
            Some(SyncErrorCode::RateLimited),
        ),
        (
            Fault::Gh(GhError::Forbidden("x".into())),
            Some(SyncErrorCode::Forbidden),
        ),
        (Fault::BlankNode, Some(SyncErrorCode::Parse)),
    ];
    for (i, (fault, want)) in table.into_iter().enumerate() {
        // What sync_org alone says about beta under this double.
        let lib = temp_db(&format!("o-lib-{i}"));
        let direct = block_on(sync_org(
            &script(&[(BETA, fault.clone())]),
            &lib.db,
            &enabled(&lib.db, BETA),
        ));
        let direct_code = direct.as_ref().err().map(SyncErrorCode::from);
        assert_eq!(direct_code, want, "case {i}: sync_org itself");

        // What the app lane reports for the same double.
        let app = temp_db(&format!("o-app-{i}"));
        let rec = Recorder::default();
        let gh = GhOrgSyncer(script(&[(ACME, Fault::None), (BETA, fault)]));
        let done = block_on(run_sync_with(&app.db, &gh, &NoDetail, &rec, ticker(0)));
        let beta = &done.orgs[1];
        assert_eq!(beta.org, "beta");
        assert_eq!(beta.error, direct_code, "case {i}: done.orgs");
        assert_eq!(beta.ok, direct.is_ok(), "case {i}");
        assert_eq!(
            beta.prs as usize,
            *direct.as_ref().unwrap_or(&0),
            "case {i}"
        );
        assert_eq!(done.orgs[0].error, None);
        assert_eq!(done.orgs[0].prs, 4);
        let progress = &rec.seen.borrow()[1].1;
        assert_eq!(progress["org"], "beta");
        assert_eq!(progress["error"], json!(direct_code), "case {i}: progress");
        assert_eq!(done.ok, direct.is_ok(), "case {i}: run ok");
    }
}

/// A DB failure inside sync_org's write step reaches the app lane as the
/// Database code for that org.
#[test]
fn s6_double_db_failure_shows_as_database_code() {
    let t = temp_db("o-db");
    break_writes(&t.db);
    let rec = Recorder::default();
    let gh = GhOrgSyncer(script(&[(ACME, Fault::None), (BETA, Fault::None)]));
    let done = block_on(run_sync_with(&t.db, &gh, &NoDetail, &rec, ticker(0)));
    for o in &done.orgs {
        assert_eq!(o.error, Some(SyncErrorCode::Database), "{}", o.org);
    }
    let lib = temp_db("o-db-lib");
    break_writes(&lib.db);
    let direct = block_on(sync_org(
        &script(&[(ACME, Fault::None)]),
        &lib.db,
        &enabled(&lib.db, ACME),
    ));
    assert!(matches!(direct, Err(OrgSyncError::Db(_))), "{direct:?}");
}

// --- S6 clause 3 (#31): per-org progress events and sync_state rows are unchanged for success and failure ---

fn state(db: &Db, scope: &str) -> Value {
    let r = read_sync_state(db, scope).unwrap().unwrap();
    json!([r.last_started, r.last_success, r.last_error])
}

/// S6 clause 3 (#31): per-org progress events and sync_state rows are
/// unchanged for success and failure.
///
/// Two runs on one database: all ok, then beta's second page fails. The
/// events and sync_state rows are the ones the pre-#31 copied body
/// produced on these fixtures (recorded at 42b21c6, before the change).
#[test]
fn s6_clause_3_events_and_sync_state_match_pre_change_baseline() {
    let t = temp_db("golden");
    let rec = Recorder::default();
    let ok = GhOrgSyncer(script(&[(ACME, Fault::None), (BETA, Fault::None)]));
    block_on(run_sync_with(&t.db, &ok, &NoDetail, &rec, ticker(0)));
    let after_ok = json!({
        "sync": state(&t.db, RUN_SCOPE),
        "acme": state(&t.db, &org_scope("acme")),
        "beta": state(&t.db, &org_scope("beta")),
    });
    let rows_ok = stored(&t.db);

    let bad = GhOrgSyncer(script(&[
        (ACME, Fault::None),
        (BETA, Fault::Gh(GhError::GraphQl(vec!["x".into()]))),
    ]));
    block_on(run_sync_with(&t.db, &bad, &NoDetail, &rec, ticker(20)));
    let after_bad = json!({
        "sync": state(&t.db, RUN_SCOPE),
        "acme": state(&t.db, &org_scope("acme")),
        "beta": state(&t.db, &org_scope("beta")),
    });

    let events: Vec<Value> = rec
        .seen
        .borrow()
        .iter()
        .map(|(n, p)| json!([n, p]))
        .collect();
    let got = json!({"events": events, "after_ok": after_ok, "after_bad": after_bad});
    let want: Value = serde_json::from_str(BASELINE).unwrap();
    assert_eq!(got, want, "\n{}", serde_json::to_string(&got).unwrap());
    // The failed run left beta's rows from the ok run in place.
    assert_eq!(stored(&t.db), rows_ok);
}

/// Recorded from the pre-#31 body (copied discover_org -> to_batch ->
/// upsert_discovery) at 42b21c6 on exactly these fixtures. #46 changed it
/// only additively: progress gains `"phase":"Discovery"`, done gains
/// `detail_prs`/`detail_error` (0/null: `NoDetail` has no batches), and the
/// run's end stamp moves two ticks later (T06 -> T08, T26 -> T28) because
/// the detail phase records its own `sync_state` row before the run ends.
/// Per-org events and per-org `sync_state` rows are byte-for-byte the same.
/// #61 changed it only additively too: each done gains `sweep_ran` (false),
/// `sweep_closed` / `sweep_unverifiable` (0) and `sweep_error` (null), as
/// `run_sync_with` has no sweep phase; no stamp moves (no sweep, no clock
/// reading).
const BASELINE: &str = r#"{"after_bad":{"acme":["T22","T23",null],"beta":["T24","T05","GraphQl"],"sync":["T21","T08","GraphQl"]},"after_ok":{"acme":["T02","T03",null],"beta":["T04","T05",null],"sync":["T01","T08",null]},"events":[["sync://progress",{"done":1,"error":null,"failed":0,"org":"acme","phase":"Discovery","prs":4,"total":2}],["sync://progress",{"done":2,"error":null,"failed":0,"org":"beta","phase":"Discovery","prs":4,"total":2}],["sync://done",{"detail_error":null,"detail_prs":0,"error":null,"finished_at":"T08","ok":true,"orgs":[{"error":null,"ok":true,"org":"acme","prs":4},{"error":null,"ok":true,"org":"beta","prs":4}],"started_at":"T01","sweep_closed":0,"sweep_error":null,"sweep_ran":false,"sweep_unverifiable":0}],["sync://progress",{"done":1,"error":null,"failed":0,"org":"acme","phase":"Discovery","prs":4,"total":2}],["sync://progress",{"done":2,"error":"GraphQl","failed":1,"org":"beta","phase":"Discovery","prs":0,"total":2}],["sync://done",{"detail_error":null,"detail_prs":0,"error":null,"finished_at":"T28","ok":false,"orgs":[{"error":null,"ok":true,"org":"acme","prs":4},{"error":"GraphQl","ok":false,"org":"beta","prs":0}],"started_at":"T21","sweep_closed":0,"sweep_error":null,"sweep_ran":false,"sweep_unverifiable":0}]]}"#;

// --- S5 clause 1 (#55): every EnabledOrg here comes from org rows seeded in a test Db via enabled_orgs ---

/// The helper hands out exactly what `enabled_orgs` returns for the seeded
/// rows, and nothing for an org row that is not enabled: an org can only
/// reach these tests by being an enabled row in the test Db.
#[test]
fn s5_clause_1_test_orgs_come_from_enabled_orgs_on_seeded_rows() {
    let t = temp_db("s5-c1");
    assert_eq!(
        vec![enabled(&t.db, ACME), enabled(&t.db, BETA)],
        enabled_orgs(&t.db).unwrap()
    );
    t.db.write(|c| {
        c.execute("UPDATE org SET enabled = 0 WHERE id = ?1", [BETA.0])?;
        Ok(())
    })
    .unwrap();
    assert_eq!(enabled_orgs(&t.db).unwrap(), vec![enabled(&t.db, ACME)]);
    let beta = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| enabled(&t.db, BETA)));
    assert!(
        beta.is_err(),
        "a disabled org row must not yield an EnabledOrg"
    );
}

// --- S5 clause 2 (#55): the same tests keep their meaning: same call counts, org ids and logins ---

/// The seeded orgs carry the ids and logins the fixtures always used
/// (acme = 1, beta = 2), and one seeded org drives sync_org to the same
/// four gh calls and Ok(4) as before. The unchanged assertions of
/// s6_gh_org_syncer_is_sync_org_on_every_path,
/// s6_gh_org_syncer_returns_sync_orgs_distinct_count_and_calls,
/// s6_gh_org_syncer_failure_leaves_prior_rows_untouched,
/// s6_double_behaviour_change_shows_in_per_org_outcome,
/// s6_double_db_failure_shows_as_database_code and
/// s6_clause_3_events_and_sync_state_match_pre_change_baseline carry the rest.
#[test]
fn s5_clause_2_seeded_orgs_keep_ids_logins_and_call_counts() {
    let t = temp_db("s5-c2");
    for (o, id, login) in [(ACME, 1, "acme"), (BETA, 2, "beta")] {
        let d = format!("{:?}", enabled(&t.db, o));
        assert!(d.contains(&format!("id: {id},")), "{d}");
        assert!(d.contains(&format!("login: {login:?}")), "{d}");
    }
    let s = script(&[(BETA, Fault::None)]);
    let r = block_on(sync_org(&s, &t.db, &enabled(&t.db, BETA)));
    assert_eq!(format!("{r:?}"), "Ok(4)");
    assert_eq!(s.calls().len(), 4);
    assert!(s.calls().iter().all(|(q, _)| q.contains("org:beta ")));
}
