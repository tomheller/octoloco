//! D6 typed query modules, tested on an in-memory DB.
//! S5 (#35): the viewer's orgs are stored disabled, listed, and toggled.

use super::orgs::{OrgRow, list_orgs, set_org_enabled, upsert_viewer_orgs};
use super::*;

fn conn() -> Connection {
    open_in_memory().unwrap()
}

/// (login, enabled) for every org, in list order.
fn flags(c: &Connection) -> Vec<(String, bool)> {
    list_orgs(c)
        .unwrap()
        .into_iter()
        .map(|o| (o.login, o.enabled))
        .collect()
}

fn f(login: &str, enabled: bool) -> (String, bool) {
    (login.to_string(), enabled)
}

fn counts(c: &Connection) -> (i64, i64) {
    let n = |sql: &str| c.query_row(sql, [], |r| r.get(0)).unwrap();
    (
        n("SELECT count(*) FROM account"),
        n("SELECT count(*) FROM org"),
    )
}

fn file_db(tag: &str) -> (Db, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("octoloco-a35-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("t.db");
    let _ = std::fs::remove_file(&path);
    (Db::open(&path).unwrap(), dir)
}

// --- S5 clause 1 (#35): viewer orgs are inserted disabled; a re-run never changes an existing flag ---

#[test]
fn s5_c1_new_orgs_are_inserted_disabled() {
    let mut c = conn();
    assert_eq!(
        upsert_viewer_orgs(&mut c, "tom", &["acme", "beta"]).unwrap(),
        2
    );
    assert_eq!(flags(&c), [f("acme", false), f("beta", false)]);
    // The flag is 0 in the table itself, not just in the mapping.
    let raw: i64 = c
        .query_row("SELECT sum(enabled) FROM org", [], |r| r.get(0))
        .unwrap();
    assert_eq!(raw, 0);
    // The account row for me was created once, lower-cased.
    let me: String = c
        .query_row("SELECT login FROM account", [], |r| r.get(0))
        .unwrap();
    assert_eq!(me, "tom");
}

#[test]
fn s5_c1_rerun_keeps_existing_flags_and_rows() {
    let mut c = conn();
    upsert_viewer_orgs(&mut c, "tom", &["acme", "beta"]).unwrap();
    set_org_enabled(&mut c, "acme", true).unwrap();
    let ids_before = list_orgs(&c).unwrap();
    // Re-run with the same list, a different case, and a new org; "beta" omitted.
    assert_eq!(
        upsert_viewer_orgs(&mut c, "Tom", &["ACME", "Acme", "gamma"]).unwrap(),
        1
    );
    assert_eq!(
        flags(&c),
        [f("acme", true), f("beta", false), f("gamma", false)]
    );
    // acme and beta are the same rows (same ids): nothing was replaced.
    let after = list_orgs(&c).unwrap();
    assert_eq!(after[0], ids_before[0]);
    assert_eq!(after[1], ids_before[1]);
    assert_eq!(counts(&c), (1, 3));
    // Twice more: still idempotent.
    for _ in 0..2 {
        assert_eq!(
            upsert_viewer_orgs(&mut c, "tom", &["acme", "gamma"]).unwrap(),
            0
        );
    }
    assert_eq!(
        flags(&c),
        [f("acme", true), f("beta", false), f("gamma", false)]
    );
}

#[test]
fn s5_c1_existing_enabled_row_from_schema_default_stays_enabled() {
    let mut c = conn();
    // A row written before #35 got the schema default (enabled = 1), in display case.
    c.execute_batch(
        "INSERT INTO account (id, host, login) VALUES (1, 'github.com', 'Tom');
         INSERT INTO org (account_id, login) VALUES (1, 'Acme');",
    )
    .unwrap();
    assert_eq!(
        upsert_viewer_orgs(&mut c, "tom", &["acme", "beta"]).unwrap(),
        1
    );
    assert_eq!(flags(&c), [f("Acme", true), f("beta", false)]);
    assert_eq!(counts(&c), (1, 2));
}

#[test]
fn s5_c1_duplicates_and_case_variants_in_one_batch_are_one_org() {
    let mut c = conn();
    assert_eq!(
        upsert_viewer_orgs(&mut c, "tom", &["Bob", "bob", "BOB", "bob"]).unwrap(),
        1
    );
    assert_eq!(flags(&c), [f("bob", false)]);
}

#[test]
fn s5_c1_one_bad_login_refuses_the_whole_batch() {
    let mut c = conn();
    upsert_viewer_orgs(&mut c, "tom", &["acme"]).unwrap();
    let before = (flags(&c), counts(&c));
    let too_long = "a".repeat(40);
    let hostile: [&str; 14] = [
        "",
        " acme",
        "ac me",
        "acme\n",
        "ac\0me",
        "ac\u{1b}[31mme",
        "-acme",
        "acme-",
        "ac--me",
        "acme/core",
        "dependabot[bot]",
        "acmé",
        "ac_me",
        &too_long,
    ];
    for bad in hostile {
        let err = upsert_viewer_orgs(&mut c, "tom", &["zeta", bad, "omega"]).unwrap_err();
        assert!(matches!(err, DbError::InvalidOrgLogin(_)), "{bad:?}: {err}");
        assert_eq!((flags(&c), counts(&c)), before, "{bad:?} wrote something");
    }
    // The longest valid login is accepted.
    upsert_viewer_orgs(&mut c, "tom", &[&"a".repeat(39)]).unwrap();
}

#[test]
fn s5_c1_bad_or_missing_me_refuses_and_rolls_back() {
    let mut c = conn();
    for me in ["", "  "] {
        assert!(matches!(
            upsert_viewer_orgs(&mut c, me, &["acme"]),
            Err(DbError::MissingMe)
        ));
    }
    assert!(matches!(
        upsert_viewer_orgs(&mut c, "to m", &["acme"]),
        Err(DbError::InvalidOrgLogin(_))
    ));
    assert_eq!(counts(&c), (0, 0));
}

#[test]
fn s5_c1_db_method_writes_on_the_writer() {
    let (db, dir) = file_db("c1");
    assert_eq!(db.upsert_viewer_orgs("tom", &["acme"]).unwrap(), 1);
    assert_eq!(db.upsert_viewer_orgs("tom", &["acme"]).unwrap(), 0);
    assert!(db.upsert_viewer_orgs("tom", &["beta", "b a d"]).is_err());
    assert_eq!(
        db.list_orgs()
            .unwrap()
            .iter()
            .map(|o| o.login.as_str())
            .collect::<Vec<_>>(),
        ["acme"]
    );
    drop(db);
    let _ = std::fs::remove_dir_all(&dir);
}

// --- S5 clause 2 (#35): list_orgs returns every org with its flag from the local DB only ---

#[test]
fn s5_c2_list_returns_every_org_with_flag_ordered_by_login() {
    let mut c = conn();
    assert!(list_orgs(&c).unwrap().is_empty());
    upsert_viewer_orgs(&mut c, "tom", &["zeta", "acme", "Mid"]).unwrap();
    set_org_enabled(&mut c, "zeta", true).unwrap();
    let rows = list_orgs(&c).unwrap();
    assert_eq!(
        rows.iter()
            .map(|o| (o.login.as_str(), o.enabled))
            .collect::<Vec<_>>(),
        [("acme", false), ("mid", false), ("zeta", true)]
    );
    // ids are the table's ids.
    let id: i64 = c
        .query_row("SELECT id FROM org WHERE login = 'zeta'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        rows[2],
        OrgRow {
            id,
            login: "zeta".into(),
            enabled: true,
            personal: false
        }
    );
}

#[test]
fn s5_c2_list_reads_from_the_pool_and_sees_raw_rows() {
    let (db, dir) = file_db("c2");
    db.upsert_viewer_orgs("tom", &["acme"]).unwrap();
    // A row from another writer (e.g. the sync tests) shows with its flag.
    db.write(|c| {
        c.execute(
            "INSERT INTO org (account_id, login, enabled) VALUES (1, 'Beta', 1)",
            [],
        )?;
        Ok(())
    })
    .unwrap();
    let rows = db.list_orgs().unwrap();
    assert_eq!(
        rows.iter()
            .map(|o| (o.login.as_str(), o.enabled))
            .collect::<Vec<_>>(),
        [("acme", false), ("Beta", true)]
    );
    drop(db);
    let _ = std::fs::remove_dir_all(&dir);
}

// --- S5 clause 3 (#35): set_org_enabled changes one org and refuses an unknown org ---

#[test]
fn s5_c3_toggle_changes_exactly_one_org() {
    let mut c = conn();
    upsert_viewer_orgs(&mut c, "tom", &["acme", "beta", "gamma"]).unwrap();
    set_org_enabled(&mut c, "BETA", true).unwrap();
    assert_eq!(
        flags(&c),
        [f("acme", false), f("beta", true), f("gamma", false)]
    );
    set_org_enabled(&mut c, "beta", true).unwrap(); // idempotent
    set_org_enabled(&mut c, "Beta", false).unwrap();
    assert_eq!(
        flags(&c),
        [f("acme", false), f("beta", false), f("gamma", false)]
    );
}

#[test]
fn s5_c3_unknown_org_is_refused_and_nothing_changes() {
    let mut c = conn();
    upsert_viewer_orgs(&mut c, "tom", &["acme"]).unwrap();
    set_org_enabled(&mut c, "acme", true).unwrap();
    let before = flags(&c);
    for login in ["nope", "acm", "acme2", "", "%", "acm_"] {
        let err = set_org_enabled(&mut c, login, false).unwrap_err();
        assert!(matches!(err, DbError::UnknownOrg(_)), "{login:?}: {err}");
        assert_eq!(flags(&c), before);
    }
}

#[test]
fn s5_c3_login_matching_two_rows_is_refused_and_rolled_back() {
    let mut c = conn();
    c.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'tom');
         INSERT INTO org (account_id, login, enabled) VALUES (1, 'Acme', 0), (1, 'acme', 0);",
    )
    .unwrap();
    let err = set_org_enabled(&mut c, "acme", true).unwrap_err();
    assert!(matches!(err, DbError::AmbiguousOrg(_)), "{err}");
    assert_eq!(flags(&c), [f("Acme", false), f("acme", false)]);
}

#[test]
fn s5_c3_db_method_toggles_on_the_writer() {
    let (db, dir) = file_db("c3");
    db.upsert_viewer_orgs("tom", &["acme", "beta"]).unwrap();
    db.set_org_enabled("Acme", true).unwrap();
    assert!(matches!(
        db.set_org_enabled("gamma", true),
        Err(DbError::UnknownOrg(_))
    ));
    assert_eq!(
        db.list_orgs()
            .unwrap()
            .iter()
            .map(|o| o.enabled)
            .collect::<Vec<_>>(),
        [true, false]
    );
    // The sync lane's S5 reader sees exactly the enabled org.
    let enabled = crate::sync::discovery::enabled_orgs(&db).unwrap();
    assert_eq!(
        enabled.iter().map(|o| o.login.as_str()).collect::<Vec<_>>(),
        ["acme"]
    );
    drop(db);
    let _ = std::fs::remove_dir_all(&dir);
}

// D6: thin round-trips through the real access functions for repos and
// PRs, PR detail, viewed state and settings. Deep cases live in each
// module's own tests.

const D6_T: &str = "2026-11-20T10:00:00Z";
const D6_SHA: &str = "0123456789abcdef0123456789abcdef01234567";

fn d6_org(c: &Connection) {
    c.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'me');
         INSERT INTO org (id, account_id, login, enabled) VALUES (1, 1, 'acme', 1);",
    )
    .unwrap();
}

fn d6_discover(c: &Connection) {
    use super::discovery::{DiscoveryBatch, PrRow, RepoRow, upsert_discovery};
    let batch = DiscoveryBatch {
        repos: vec![RepoRow {
            node_id: "R1".into(),
            name: "web".into(),
            full_name: "acme/web".into(),
            default_branch: Some("main".into()),
            is_archived: false,
        }],
        prs: vec![PrRow {
            node_id: "PR1".into(),
            repo_node_id: "R1".into(),
            number: 7,
            title: "Fix it".into(),
            body: None,
            url: "https://github.com/acme/web/pull/7".into(),
            author_login: Some("bob".into()),
            state: "OPEN".into(),
            is_draft: false,
            head_ref: Some("fix".into()),
            head_sha: Some(D6_SHA.into()),
            base_ref: Some("main".into()),
            review_decision: None,
            mergeable: None,
            merge_state_status: None,
            ci_state: None,
            additions: Some(3),
            deletions: Some(1),
            changed_files: Some(2),
            created_at: D6_T.into(),
            remote_updated_at: D6_T.into(),
            closed_at: None,
            merged_at: None,
            participants: vec![],
            labels: vec![],
        }],
    };
    upsert_discovery(c, 1, &batch, D6_T).unwrap();
}

#[test]
fn d6_repo_and_pr_round_trip_through_discovery() {
    let c = conn();
    d6_org(&c);
    d6_discover(&c);
    let repo: (String, String, i64) = c
        .query_row(
            "SELECT node_id, full_name, org_id FROM repo WHERE name = 'web'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(repo, ("R1".into(), "acme/web".into(), 1));
    let pr: (i64, String, String, Option<String>) = c
        .query_row(
            "SELECT pr.number, pr.title, pr.state, pr.head_sha
             FROM pull_request pr JOIN repo r ON r.id = pr.repo_id
             WHERE pr.node_id = 'PR1' AND r.node_id = 'R1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!(pr, (7, "Fix it".into(), "OPEN".into(), Some(D6_SHA.into())));
}

#[test]
fn d6_pr_detail_round_trips() {
    use super::detail::{DetailBatch, PrDetail, ReviewRow, load_detail, store_detail};
    let c = conn();
    d6_org(&c);
    d6_discover(&c);
    let review = ReviewRow {
        id: "RV1".into(),
        author_login: Some("carol".into()),
        state: "APPROVED".into(),
        commit_sha: Some(D6_SHA.into()),
        submitted_at: Some(D6_T.into()),
    };
    let batch = DetailBatch {
        prs: vec![PrDetail {
            pr_node_id: "PR1".into(),
            reviews: vec![review.clone()],
            ..PrDetail::default()
        }],
    };
    store_detail(&c, &batch, D6_T).unwrap();
    let loaded = load_detail(&c, "PR1").unwrap().expect("detail stored");
    assert_eq!(loaded.pr_node_id, "PR1");
    assert_eq!(loaded.reviews, vec![review]);
    assert!(load_detail(&c, "NOPE").unwrap().is_none());
}

#[test]
fn d6_viewed_state_set_and_read() {
    let c = conn();
    super::viewed::mark_pr_viewed(&c, "PR1", D6_T, D6_SHA).unwrap();
    let got: (Option<String>, Option<String>) = c
        .query_row(
            "SELECT last_viewed_at, last_viewed_sha FROM pr_local_state WHERE pr_id = 'PR1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(got, (Some(D6_T.into()), Some(D6_SHA.into())));
}

#[test]
fn d6_settings_save_and_load() {
    use crate::settings::{Settings, load, save};
    let c = conn();
    assert_eq!(load(&c).unwrap(), Settings::default());
    let s = Settings {
        stale_days: 3,
        sync_interval_s: 60,
        sweep_interval_s: 1800,
        worktree_root: "/tmp/wt".into(),
        muted_bots: vec!["renovate[bot]".into()],
        ignored_checks: Vec::new(),
        hide_drafts: false,
    };
    save(&c, &s).unwrap();
    assert_eq!(load(&c).unwrap(), s);
}
