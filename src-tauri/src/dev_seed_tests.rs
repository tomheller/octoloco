//! The development seed produces an inbox that exercises every common
//! reason, and the review planner can plan over it.

use super::*;
use crate::commands::inbox::{Bucket, inbox_list_with};
use crate::commands::session_plan::plan_review_session_with;
use crate::inbox::session_plan::SessionOrder;
use std::path::PathBuf;

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn seeded(tag: &str) -> (Dir, Db) {
    let dir = std::env::temp_dir().join(format!("octoloco-seed-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    seed_dir(&dir).unwrap();
    let db = Db::open_in_dir(&dir).unwrap();
    (Dir(dir), db)
}

fn reasons(db: &Db, bucket: Bucket) -> Vec<String> {
    let mut r: Vec<String> = inbox_list_with(db, bucket, None)
        .unwrap()
        .into_iter()
        .map(|x| x.reason)
        .collect();
    r.sort();
    r
}

#[test]
fn needs_me_shows_each_reason_the_inbox_has_for_review_and_for_my_own_prs() {
    let (_d, db) = seeded("reasons");
    let got = reasons(&db, Bucket::NeedsMe);
    for want in [
        "REVIEW_REQUESTED",
        "RE_REVIEW_REQUESTED",
        "NEW_COMMITS_SINCE_MY_REVIEW",
        "CHANGES_REQUESTED",
        "CI_FAILING",
        "MERGE_CONFLICT",
        "READY_TO_MERGE",
    ] {
        assert!(got.iter().any(|r| r == want), "{want} in {got:?}");
    }
}

#[test]
fn waiting_pinned_and_done_are_populated_too() {
    let (_d, db) = seeded("buckets");
    assert!(!reasons(&db, Bucket::Waiting).is_empty());
    assert_eq!(inbox_list_with(&db, Bucket::Pinned, None).unwrap().len(), 1);
    assert_eq!(inbox_list_with(&db, Bucket::Done, None).unwrap().len(), 1);
}

#[test]
fn rows_carry_sizes_and_review_estimates() {
    let (_d, db) = seeded("rows");
    let rows = inbox_list_with(&db, Bucket::NeedsMe, None).unwrap();
    let billing = rows.iter().find(|r| r.number == 412).unwrap();
    assert_eq!(billing.additions, Some(412));
    assert!(billing.est_min.is_some());
    let own = rows.iter().find(|r| r.reason == "CI_FAILING").unwrap();
    assert_eq!(own.est_min, None);
}

#[test]
fn the_lockfile_heavy_pr_is_estimated_from_its_files_not_its_totals() {
    let (_d, db) = seeded("lock");
    let rows = inbox_list_with(&db, Bucket::NeedsMe, None).unwrap();
    let big = rows.iter().find(|r| r.number == 733).unwrap();
    // 2140 + 310 raw lines would be 64 minutes; the lockfile counts a tenth.
    assert!(big.est_min.unwrap() < 30.0, "{:?}", big.est_min);
}

#[test]
fn the_planner_plans_a_session_over_the_seed() {
    let (_d, db) = seeded("plan");
    let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let p = plan_review_session_with(&db, 60, SessionOrder::Value, 1.0, &now).unwrap();
    assert!(p.items.len() >= 3, "{:?}", p.items.len());
    // My own PRs that need fixing are never offered.
    assert!(p.items.iter().all(|i| i.reason != "CI_FAILING"
        && i.reason != "MERGE_CONFLICT"
        && i.reason != "CHANGES_REQUESTED"));
}

#[test]
fn seeding_twice_into_one_directory_is_refused_rather_than_duplicated() {
    let (d, _db) = seeded("twice");
    assert!(seed_dir(&d.0).is_err());
}
