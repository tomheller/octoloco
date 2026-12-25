//! #45 (S2, S11): the detail sync loop fetches only changed or opened PRs,
//! in batches of at most `MAX_BATCH`, through the `GhClient` trait. Every
//! "no gh call" claim is proven by behaviour: a counting fake `gh` records
//! each call it receives.

use super::detail::*;
use super::detail_test_support::*;
use crate::gh::detail::{
    Actor, CheckRun, Comment, MAX_BATCH, PrDetail, Review, ReviewState, Thread,
};

fn no_recompute(_: &rusqlite::Transaction, _: &[String]) -> crate::db::DbResult<()> {
    Ok(())
}

async fn run(gh: &FakeGh, db: &crate::db::Db, opened: &[String]) -> DetailRun {
    sync_details(gh, db, opened, NOW, no_recompute)
        .await
        .unwrap()
}

// --- S2 clause 1 (#45): only PRs whose remote update time or head sha changed, or that were opened, are fetched ---

#[tokio::test]
async fn s2_clause1_never_fetched_prs_are_all_fetched_once() {
    let t = temp_db("c1-new");
    discover(&t.db, &[(1, T1, None), (2, T1, None), (3, T1, None)]);
    let gh = FakeGh::with(&[(1, T1, SHA_A), (2, T1, SHA_A), (3, T1, SHA_A)]);
    let r = run(&gh, &t.db, &[]).await;
    assert_eq!(sorted(gh.fetched()), ids([1, 2, 3]));
    assert_eq!(r.stored(), 3);
    for n in [1, 2, 3] {
        assert!(has_detail(&t.db, n));
        assert_eq!(
            version(&t.db, n),
            Some((Some(T1.into()), Some(SHA_A.into())))
        );
    }
}

#[tokio::test]
async fn s2_clause1_only_changed_updated_at_head_sha_or_opened_prs_are_fetched() {
    let t = temp_db("c1-changed");
    let all = [1, 2, 3, 4, 5];
    discover(&t.db, &all.map(|n| (n, T1, None)));
    let gh = FakeGh::with(&all.map(|n| (n, T1, SHA_A)));
    run(&gh, &t.db, &[]).await;
    gh.reset();

    // #2: remote updatedAt moved on. #3: discovery now knows a new head
    // sha. #4: the user opened it. #1 and #5: untouched.
    gh.set(2, T2, SHA_A);
    gh.set(3, T1, SHA_B);
    discover(
        &t.db,
        &[
            (1, T1, None),
            (2, T2, None),
            (3, T1, Some(SHA_B)),
            (4, T1, None),
            (5, T1, None),
        ],
    );
    let r = run(&gh, &t.db, &ids([4])).await;

    assert_eq!(gh.calls().len(), 1, "one batch for three PRs");
    assert_eq!(sorted(gh.fetched()), ids([2, 3, 4]));
    assert_eq!(r.stored(), 3);
    assert_eq!(
        version(&t.db, 2),
        Some((Some(T2.into()), Some(SHA_A.into())))
    );
    assert_eq!(
        version(&t.db, 3),
        Some((Some(T1.into()), Some(SHA_B.into())))
    );
}

#[tokio::test]
async fn s2_clause1_changed_prs_selection_matches_what_is_fetched() {
    let t = temp_db("c1-select");
    discover(&t.db, &[(1, T1, None), (2, T1, None)]);
    let gh = FakeGh::with(&[(1, T1, SHA_A), (2, T1, SHA_A)]);
    run(&gh, &t.db, &[]).await;
    discover(&t.db, &[(1, T1, None), (2, T2, None)]);
    let sel = t.db.read(|c| changed_prs(c, &[])).unwrap();
    assert_eq!(sel, ids([2]));
    // Opened ids come first, once; an opened id that is not stored is dropped.
    let opened = vec![pr_id(1), "PR_kwDONotStored".into(), pr_id(2)];
    let sel = t.db.read(|c| changed_prs(c, &opened)).unwrap();
    assert_eq!(sel, ids([1, 2]));
}

// --- S11 clause 2 (#45): batches are bounded (at most MAX_BATCH PRs per aliased query by node id) ---

#[tokio::test]
async fn s11_clause2_batches_hold_at_most_max_batch_prs_and_each_pr_once() {
    let t = temp_db("c2-bounded");
    let n_prs = 2 * MAX_BATCH as u64 + 3;
    let all: Vec<u64> = (1..=n_prs).collect();
    let seen: Vec<Seen> = all.iter().map(|&n| (n, T1, None)).collect();
    discover(&t.db, &seen);
    let remote: Vec<(u64, &str, &str)> = all.iter().map(|&n| (n, T1, SHA_A)).collect();
    let gh = FakeGh::with(&remote);
    let r = run(&gh, &t.db, &[]).await;

    let sizes: Vec<usize> = gh.calls().iter().map(Vec::len).collect();
    assert_eq!(sizes, vec![MAX_BATCH, MAX_BATCH, 3]);
    assert!(r.batches.iter().all(|b| b.ids.len() <= MAX_BATCH));
    assert_eq!(sorted(gh.fetched()), sorted(ids(all.clone())));
    assert_eq!(r.stored(), all.len());
}

// --- S2 clause 3 (#45): a second run with nothing changed makes no gh call ---

#[tokio::test]
async fn s2_clause3_second_run_with_nothing_changed_makes_no_gh_call() {
    let t = temp_db("c3-noop");
    let all: Vec<u64> = (1..=12).collect();
    let seen: Vec<Seen> = all.iter().map(|&n| (n, T1, None)).collect();
    discover(&t.db, &seen);
    let remote: Vec<(u64, &str, &str)> = all.iter().map(|&n| (n, T1, SHA_A)).collect();
    let gh = FakeGh::with(&remote);
    run(&gh, &t.db, &[]).await;
    assert_eq!(gh.calls().len(), 2);
    gh.reset();

    let r = run(&gh, &t.db, &[]).await;
    assert!(gh.calls().is_empty(), "no gh call: {:?}", gh.calls());
    assert!(r.batches.is_empty());
}

#[tokio::test]
async fn s2_clause3_rediscovery_with_same_values_still_makes_no_gh_call() {
    let t = temp_db("c3-rediscover");
    discover(&t.db, &[(1, T1, None), (2, T1, None)]);
    let gh = FakeGh::with(&[(1, T1, SHA_A), (2, T1, SHA_A)]);
    run(&gh, &t.db, &[]).await;
    gh.reset();
    // Discovery runs again and reports the same updatedAt (and, for #2,
    // the head sha detail already recorded).
    discover(&t.db, &[(1, T1, None), (2, T1, Some(SHA_A))]);
    run(&gh, &t.db, &[]).await;
    assert_eq!(gh.calls().len(), 0);
}

/// The detail can be newer than the search that listed the PR: it changed in
/// between, and once merged the search never lists it again.
#[tokio::test]
async fn s2_a_pr_whose_detail_is_newer_than_its_listing_is_not_fetched_again() {
    let t = temp_db("newer");
    discover(&t.db, &[(1, T1, Some(SHA_A))]);
    let gh = FakeGh::with(&[(1, T2, SHA_B)]);
    run(&gh, &t.db, &[]).await;
    gh.reset();
    run(&gh, &t.db, &[]).await;
    assert!(gh.calls().is_empty(), "{:?}", gh.calls());
}

/// I3: what people say on a PR is stored as events, which bring it back.
#[test]
fn reviews_and_comments_become_events() {
    let d = to_rows(&odd_detail());
    let got: Vec<(&str, &str, Option<&str>)> = d
        .events
        .iter()
        .map(|e| (e.id.as_str(), e.kind.as_str(), e.actor_login.as_deref()))
        .collect();
    assert_eq!(
        got,
        [
            ("PRR_1", "REVIEW", Some("bob")),
            ("IC_1", "COMMENT", None),
            ("PRRC_1", "COMMENT", Some("bob")),
        ],
        "a pending review is no event"
    );
}

/// S11: values the tables refuse are dropped or cut on the way in, so one of
/// them does not keep a whole batch from ever being stored.
#[test]
fn odd_values_do_not_fail_the_batch() {
    let t = temp_db("odd");
    discover(&t.db, &[(1, T1, None)]);
    let rows = to_rows(&odd_detail());
    let check = &rows.check_runs[0];
    assert_eq!(check.name.chars().count(), 255);
    assert_eq!(
        (&check.status, &check.conclusion, &check.details_url),
        (&None, &None, &None)
    );
    assert_eq!(rows.threads[0].line, None);
    let batch = crate::db::detail::DetailBatch { prs: vec![rows] };
    t.db.write(|c| crate::db::detail::store_detail_then(c, &batch, NOW, |_, _| Ok(())))
        .unwrap();
    assert!(has_detail(&t.db, 1));
}

/// U78: descriptions, summaries and general comments are stored in full, and
/// the search, which does not ask for the description, leaves it alone.
#[test]
fn what_people_wrote_is_stored_in_full() {
    let t = temp_db("talk");
    discover(&t.db, &[(1, T1, None)]);
    let d = odd_detail();
    let batch = crate::db::detail::DetailBatch {
        prs: vec![to_rows(&d)],
    };
    t.db.write(|c| {
        crate::db::detail::store_detail_then(c, &batch, NOW, |tx, _| {
            store_talk(tx, std::slice::from_ref(&d))
        })
    })
    .unwrap();
    discover(&t.db, &[(1, T1, None)]);
    let got = t.db.read(|c| crate::db::talk::load(c, &pr_id(1))).unwrap();
    assert_eq!(got.body.as_deref(), Some("Why:\n- it broke"));
    let mut said: Vec<_> = got
        .said
        .iter()
        .map(|s| (s.id.as_str(), s.body.as_str(), s.cut))
        .collect();
    said.sort_unstable();
    // The pending review is not said yet.
    assert_eq!(
        said,
        [("IC_1", "**hi**", false), ("PRR_1", "Looks *good*", false)]
    );
    assert_eq!((got.threads_total, got.more), (Some(120), false));
    let fork: bool =
        t.db.read(|c| Ok(c.query_row("SELECT is_fork FROM pull_request", [], |r| r.get(0))?))
            .unwrap();
    assert!(fork);
}

fn odd_detail() -> PrDetail {
    let who = |login: &str| {
        Some(Actor {
            login: login.into(),
            is_bot: false,
        })
    };
    let comment = |id: &str, author| Comment {
        id: id.into(),
        author,
        body: "hi".into(),
        markdown: Some("**hi**".into()),
        url: "https://github.com/acme/widgets/pull/1#c".into(),
        created_at: T1.into(),
    };
    let review = |id: &str, state, at: Option<&str>| Review {
        id: id.into(),
        author: who("bob"),
        state,
        commit_sha: None,
        submitted_at: at.map(Into::into),
        body: "Looks *good*".into(),
    };
    PrDetail {
        node_id: pr_id(1),
        number: 1,
        updated_at: T1.into(),
        head_sha: SHA_A.into(),
        is_fork: true,
        body: "Why:\r\n- it broke\u{7}".into(),
        threads_total: Some(120),
        comments_total: Some(1),
        reviews: vec![
            review("PRR_1", ReviewState::Approved, Some(T1)),
            review("PRR_2", ReviewState::Pending, None),
        ],
        threads: vec![Thread {
            id: "PRRT_1".into(),
            path: "src/a.rs".into(),
            line: Some(0),
            old_side: false,
            start_line: None,
            start_old_side: false,
            is_resolved: false,
            is_outdated: false,
            comments: vec![comment("PRRC_1", who("bob"))],
        }],
        comments: vec![comment("IC_1", who("-legacy-_name"))],
        check_runs: vec![CheckRun {
            id: "CR_1".into(),
            name: "é\n".repeat(400),
            status: "BRAND_NEW".into(),
            conclusion: Some("BRAND_NEW".into()),
            details_url: Some("http://ci.example/job/1".into()),
            completed_at: None,
        }],
        events: vec![],
        files: vec![],
        files_total: 0,
    }
}
