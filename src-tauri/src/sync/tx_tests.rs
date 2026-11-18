//! #45 (S14): each detail batch is stored in its own transaction, with the
//! `pr_derived` recompute hook run inside it; a failing batch rolls back
//! only itself and leaves the other batches stored.

use super::detail::*;
use super::detail_test_support::*;
use crate::db::{Db, DbError, DbResult};
use crate::gh::detail::MAX_BATCH;
use rusqlite::Transaction;
use std::sync::Mutex;

fn no_recompute(_: &Transaction, _: &[String]) -> DbResult<()> {
    Ok(())
}

/// 25 PRs, never fetched: three batches (10, 10, 5).
fn seed(tag: &str) -> (TempDb, Vec<u64>) {
    let t = temp_db(tag);
    let all: Vec<u64> = (1..=25).collect();
    let seen: Vec<Seen> = all.iter().map(|&n| (n, T1, None)).collect();
    discover(&t.db, &seen);
    (t, all)
}

fn fake(all: &[u64]) -> FakeGh {
    let remote: Vec<(u64, &str, &str)> = all.iter().map(|&n| (n, T1, SHA_A)).collect();
    FakeGh::with(&remote)
}

/// The PRs of each batch, by number, as the run sent them.
fn batch_numbers(r: &DetailRun) -> Vec<Vec<u64>> {
    r.batches
        .iter()
        .map(|b| {
            b.ids
                .iter()
                .map(|i| i[i.len() - 4..].parse().unwrap())
                .collect()
        })
        .collect()
}

fn assert_stored(db: &Db, ns: &[u64], stored: bool) {
    for &n in ns {
        assert_eq!(has_detail(db, n), stored, "PR {n} detail rows");
        assert_eq!(version(db, n).is_some(), stored, "PR {n} recorded version");
    }
}

// --- S14 clause 2 (#45): a failing batch leaves the other batches stored ---

#[tokio::test]
async fn s14_clause2_failing_gh_batch_leaves_other_batches_stored() {
    let (t, all) = seed("c2-gh");
    let order = t.db.read(|c| changed_prs(c, &[])).unwrap();
    let mut gh = fake(&all);
    // Poison one PR of the second batch: gh fails that whole query.
    gh.gh_fail.insert(order[MAX_BATCH + 2].clone());
    let r = sync_details(&gh, &t.db, &[], NOW, no_recompute)
        .await
        .unwrap();

    assert_eq!(gh.calls().len(), 3, "the loop goes on after the failure");
    let b = batch_numbers(&r);
    assert!(r.batches[0].result.is_ok());
    assert!(matches!(r.batches[1].result, Err(DetailSyncError::Gh(_))));
    assert!(r.batches[2].result.is_ok());
    assert_stored(&t.db, &b[0], true);
    assert_stored(&t.db, &b[1], false);
    assert_stored(&t.db, &b[2], true);

    // The failed PRs stay selected and are fetched (only they) next run.
    let gh2 = fake(&all);
    let r2 = sync_details(&gh2, &t.db, &[], NOW, no_recompute)
        .await
        .unwrap();
    assert_eq!(sorted(gh2.fetched()), sorted(r.batches[1].ids.clone()));
    assert_eq!(r2.stored(), b[1].len());
    assert_stored(&t.db, &all, true);
}

#[tokio::test]
async fn s14_clause2_failing_db_batch_rolls_back_only_itself() {
    let (t, all) = seed("c2-db");
    let order = t.db.read(|c| changed_prs(c, &[])).unwrap();
    let mut gh = fake(&all);
    // One PR of the third batch comes back with a row the DB refuses.
    gh.bad_row.insert(order[2 * MAX_BATCH + 1].clone());
    let r = sync_details(&gh, &t.db, &[], NOW, no_recompute)
        .await
        .unwrap();

    let b = batch_numbers(&r);
    assert!(r.batches[0].result.is_ok());
    assert!(r.batches[1].result.is_ok());
    assert!(matches!(
        r.batches[2].result,
        Err(DetailSyncError::Db(DbError::InvalidDetail { .. }))
    ));
    assert_stored(&t.db, &b[0], true);
    assert_stored(&t.db, &b[1], true);
    // No partial batch: the valid PRs of the failed batch are not stored.
    assert_stored(&t.db, &b[2], false);
}

#[tokio::test]
async fn s14_clause2_recompute_runs_inside_each_batch_transaction() {
    let (t, all) = seed("c2-recompute");
    let gh = fake(&all);
    let seen: Mutex<Vec<Vec<String>>> = Mutex::new(Vec::new());
    let r = sync_details(&gh, &t.db, &[], NOW, |tx: &Transaction, prs: &[String]| {
        // Inside the transaction the batch's rows and versions are visible.
        for p in prs {
            let n: i64 =
                tx.query_row("SELECT count(*) FROM comment WHERE pr_id = ?1", [p], |r| {
                    r.get(0)
                })?;
            assert_eq!(n, 1, "{p} rows visible to recompute");
            let v: i64 = tx.query_row(
                "SELECT count(*) FROM sync_state WHERE scope = ?1",
                [detail_scope(p)],
                |r| r.get(0),
            )?;
            assert_eq!(v, 1, "{p} version visible to recompute");
        }
        seen.lock().unwrap().push(prs.to_vec());
        Ok(())
    })
    .await
    .unwrap();
    let seen = seen.into_inner().unwrap();
    assert_eq!(seen.len(), 3, "one recompute per batch transaction");
    let sent: Vec<Vec<String>> = r.batches.iter().map(|b| b.ids.clone()).collect();
    assert_eq!(seen, sent);
}

#[tokio::test]
async fn s14_clause2_failing_recompute_rolls_back_its_batch_only() {
    let (t, all) = seed("c2-recompute-fail");
    let order = t.db.read(|c| changed_prs(c, &[])).unwrap();
    let poison = order[0].clone();
    let gh = fake(&all);
    let r = sync_details(&gh, &t.db, &[], NOW, |_: &Transaction, prs: &[String]| {
        if prs.contains(&poison) {
            return Err(DbError::UnknownPr(poison.clone()));
        }
        Ok(())
    })
    .await
    .unwrap();
    let b = batch_numbers(&r);
    assert!(r.batches[0].result.is_err());
    assert_stored(&t.db, &b[0], false);
    assert_stored(&t.db, &b[1], true);
    assert_stored(&t.db, &b[2], true);
}
