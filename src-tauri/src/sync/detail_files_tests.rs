//! #122 (U9): a detail sync run stores each fetched PR's changed files
//! through `store_pr_files_in` and its total through `set_pr_files_total`,
//! inside the batch's transaction. Proven on the real `sync_details` path
//! with the counting fake `gh`.

use super::detail::*;
use super::detail_test_support::*;
use crate::db::pr_files::PrFileRow;
use crate::db::{Db, DbError, DbResult};
use crate::gh::detail::MAX_FILES;
use rusqlite::Transaction;

fn no_recompute(_: &Transaction, _: &[String]) -> DbResult<()> {
    Ok(())
}

async fn run(gh: &FakeGh, db: &Db) -> DetailRun {
    sync_details(gh, db, &[], NOW, no_recompute).await.unwrap()
}

fn files(db: &Db, n: u64) -> Vec<PrFileRow> {
    db.pr_files(&pr_id(n)).unwrap()
}

fn changed_files(db: &Db, n: u64) -> Option<i64> {
    db.read(|c| {
        Ok(c.query_row(
            "SELECT changed_files FROM pull_request WHERE node_id = ?1",
            [pr_id(n)],
            |r| r.get(0),
        )?)
    })
    .unwrap()
}

fn row(path: &str, additions: u32, deletions: u32, status: &str) -> PrFileRow {
    PrFileRow {
        path: path.into(),
        additions,
        deletions,
        status: status.into(),
    }
}

/// A page of `k` distinct modified files.
fn page(k: usize) -> Vec<(String, u64, u64, &'static str)> {
    (0..k)
        .map(|i| (format!("src/f{i:03}.rs"), 1, 0, "MODIFIED"))
        .collect()
}

fn set_page(gh: &FakeGh, n: u64, total: u64, p: &[(String, u64, u64, &str)]) {
    let refs: Vec<(&str, u64, u64, &str)> = p
        .iter()
        .map(|(a, b, c, d)| (a.as_str(), *b, *c, *d))
        .collect();
    gh.set_files(n, total, &refs);
}

// --- clause 1: a detail run stores the fetched files of each changed PR ---

#[tokio::test]
async fn detail_run_stores_each_prs_fetched_files() {
    let t = temp_db("files-store");
    discover(&t.db, &[(1, T1, None), (2, T1, None)]);
    let gh = FakeGh::with(&[(1, T1, SHA_A), (2, T1, SHA_A)]);
    gh.set_files(
        1,
        4,
        &[
            ("src/main.rs", 10, 2, "MODIFIED"),
            ("README.md", 3, 0, "ADDED"),
            ("old.txt", 0, 7, "DELETED"),
            ("lib/new.rs", 1, 1, "RENAMED"),
        ],
    );

    let r = run(&gh, &t.db).await;
    assert_eq!(r.stored(), 2);
    assert_eq!(
        files(&t.db, 1),
        vec![
            row("README.md", 3, 0, "added"),
            row("lib/new.rs", 1, 1, "renamed"),
            row("old.txt", 0, 7, "removed"),
            row("src/main.rs", 10, 2, "modified"),
        ]
    );
    assert_eq!(changed_files(&t.db, 1), Some(4));
    // A PR with no changed files stores none, and a total of 0.
    assert!(files(&t.db, 2).is_empty());
    assert_eq!(changed_files(&t.db, 2), Some(0));
}

// --- clause 2: a truncated list stores what it got and marks the list
// truncated (changed_files > stored rows) without failing the run ---

#[tokio::test]
async fn truncated_files_store_the_page_and_the_total_without_failing() {
    let t = temp_db("files-truncated");
    discover(&t.db, &[(1, T1, None), (2, T1, None)]);
    let gh = FakeGh::with(&[(1, T1, SHA_A), (2, T1, SHA_A)]);
    let p = page(MAX_FILES);
    set_page(&gh, 1, 250, &p);
    gh.set_files(2, 1, &[("a.rs", 1, 1, "MODIFIED")]);

    let r = run(&gh, &t.db).await;
    assert!(r.batches.iter().all(|b| b.result.is_ok()), "{r:?}");
    assert_eq!(r.stored(), 2);
    assert!(has_detail(&t.db, 1));
    assert!(version(&t.db, 1).is_some());

    let stored = files(&t.db, 1);
    assert_eq!(stored.len(), MAX_FILES);
    assert_eq!(changed_files(&t.db, 1), Some(250));
    assert!(
        changed_files(&t.db, 1).unwrap() > stored.len() as i64,
        "truncated"
    );
    // The untruncated PR in the same batch: total equals stored rows.
    assert_eq!(files(&t.db, 2), vec![row("a.rs", 1, 1, "modified")]);
    assert_eq!(changed_files(&t.db, 2), Some(1));

    // A later discovery keeps the stored total, so the mark survives.
    discover(&t.db, &[(1, T1, Some(SHA_A)), (2, T1, Some(SHA_A))]);
    assert_eq!(changed_files(&t.db, 1), Some(250));
}

// --- clause 3: files share the transaction of the PR's other detail ---

#[tokio::test]
async fn failure_after_files_rolls_them_back_with_the_batch() {
    let t = temp_db("files-rollback");
    discover(&t.db, &[(1, T1, None), (2, T1, None)]);
    let gh = FakeGh::with(&[(1, T1, SHA_A), (2, T1, SHA_A)]);
    gh.set_files(1, 1, &[("old.rs", 1, 0, "ADDED")]);
    run(&gh, &t.db).await;
    assert_eq!(files(&t.db, 1), vec![row("old.rs", 1, 0, "added")]);

    // PR 1 changes remotely; PR 3 is new. The recompute, which runs after
    // the files are written, fails the batch.
    discover(&t.db, &[(1, T2, None), (3, T1, None)]);
    gh.set(1, T2, SHA_B);
    gh.set(3, T1, SHA_A);
    gh.set_files(
        1,
        2,
        &[("new.rs", 5, 0, "ADDED"), ("x.rs", 1, 1, "MODIFIED")],
    );
    gh.set_files(3, 1, &[("three.rs", 2, 0, "ADDED")]);
    let r = sync_details(&gh, &t.db, &[], NOW, |_: &Transaction, _: &[String]| {
        Err(DbError::UnknownPr("poisoned".into()))
    })
    .await
    .unwrap();
    assert_eq!(r.batches.len(), 1);
    assert!(r.batches[0].result.is_err());

    // Everything the batch wrote is gone: old files and total stay for
    // PR 1, PR 3 has neither files nor a total nor detail.
    assert_eq!(files(&t.db, 1), vec![row("old.rs", 1, 0, "added")]);
    assert_eq!(changed_files(&t.db, 1), Some(1));
    assert!(files(&t.db, 3).is_empty());
    assert_eq!(changed_files(&t.db, 3), None);
    assert!(!has_detail(&t.db, 3));

    // The next good run stores the new files.
    run(&gh, &t.db).await;
    assert_eq!(
        files(&t.db, 1),
        vec![row("new.rs", 5, 0, "added"), row("x.rs", 1, 1, "modified")]
    );
    assert_eq!(changed_files(&t.db, 1), Some(2));
    assert_eq!(files(&t.db, 3), vec![row("three.rs", 2, 0, "added")]);
}

#[tokio::test]
async fn a_bad_detail_row_stores_no_files_for_its_batch() {
    let t = temp_db("files-badrow");
    discover(&t.db, &[(1, T1, None)]);
    let mut gh = FakeGh::with(&[(1, T1, SHA_A)]);
    gh.bad_row.insert(pr_id(1));
    gh.set_files(1, 1, &[("a.rs", 1, 0, "ADDED")]);
    let r = run(&gh, &t.db).await;
    assert!(r.batches[0].result.is_err());
    assert!(files(&t.db, 1).is_empty());
    assert_eq!(changed_files(&t.db, 1), None);
}

// --- reruns never duplicate files ---

#[tokio::test]
async fn reruns_replace_files_and_never_duplicate() {
    let t = temp_db("files-rerun");
    discover(&t.db, &[(1, T1, None)]);
    let gh = FakeGh::with(&[(1, T1, SHA_A)]);
    gh.set_files(1, 2, &[("a.rs", 1, 0, "ADDED"), ("b.rs", 2, 2, "MODIFIED")]);
    run(&gh, &t.db).await;
    let first = files(&t.db, 1);
    assert_eq!(first.len(), 2);

    // Unchanged: no gh call, same rows.
    gh.reset();
    let r = run(&gh, &t.db).await;
    assert!(gh.fetched().is_empty());
    assert_eq!(r.stored(), 0);
    assert_eq!(files(&t.db, 1), first);

    // Changed with the same files: refetched, still exactly the same rows.
    discover(&t.db, &[(1, T2, None)]);
    gh.set(1, T2, SHA_A);
    let r = run(&gh, &t.db).await;
    assert_eq!(r.stored(), 1);
    assert_eq!(files(&t.db, 1), first);
    assert_eq!(changed_files(&t.db, 1), Some(2));
}
