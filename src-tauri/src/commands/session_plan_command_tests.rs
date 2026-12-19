//! U46-U48: `plan_review_session` reads the waiting PRs, their sizes, request
//! times and requesters from SQLite and returns the planner's answer.

use super::*;
use crate::db::discovery::{DiscoveryBatch, PrRow, RepoRow};
use crate::db::pr_files::PrFileRow;
use std::path::PathBuf;

const REPO: &str = "R_kgDOSessionPlan";
const NOW: &str = "2026-11-10T12:00:00Z";

struct TempDb {
    db: Db,
    dir: PathBuf,
}

impl Drop for TempDb {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn id(n: i64) -> String {
    format!("PR_kwDOSessionPlan{n:04}")
}

fn pr(n: i64, author: &str, additions: i64, changed_files: Option<i64>) -> PrRow {
    PrRow {
        node_id: id(n),
        repo_node_id: REPO.into(),
        number: n,
        title: format!("PR {n}"),
        body: None,
        url: format!("https://github.com/acme/widgets/pull/{n}"),
        author_login: Some(author.into()),
        state: "OPEN".into(),
        is_draft: false,
        head_ref: None,
        head_sha: None,
        base_ref: None,
        review_decision: None,
        mergeable: None,
        merge_state_status: None,
        ci_state: Some("SUCCESS".into()),
        additions: Some(additions),
        deletions: Some(0),
        changed_files,
        created_at: "2026-11-01T10:00:00Z".into(),
        remote_updated_at: "2026-11-10T10:00:00Z".into(),
        closed_at: None,
        merged_at: None,
        participants: vec![],
        labels: vec![],
    }
}

fn temp_db(tag: &str, prs: Vec<PrRow>, with_account: bool) -> TempDb {
    let dir = std::env::temp_dir().join(format!("octoloco-sp-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("t.db")).unwrap();
    db.write(|c| {
        if with_account {
            c.execute("INSERT INTO account (id, login) VALUES (1, 'me')", [])?;
        }
        c.execute(
            "INSERT INTO account (id, login) VALUES (2, 'other') ON CONFLICT DO NOTHING",
            [],
        )?;
        c.execute(
            "INSERT INTO org (id, account_id, login, enabled) VALUES (1, 2, 'acme', 1)",
            [],
        )?;
        Ok(())
    })
    .unwrap();
    db.upsert_discovery(
        1,
        &DiscoveryBatch {
            repos: vec![RepoRow {
                node_id: REPO.into(),
                name: "widgets".into(),
                full_name: "acme/widgets".into(),
                default_branch: None,
                is_archived: false,
            }],
            prs,
        },
    )
    .unwrap();
    TempDb { db, dir }
}

fn derive(db: &Db, n: i64, bucket: &str, reason: &str, my_role: &str) {
    db.write(|c| {
        c.execute(
            "INSERT INTO pr_derived (pr_id, my_role, bucket, reason, urgency, computed_at)
             VALUES (?1, ?2, ?3, ?4, 50, 't')",
            rusqlite::params![id(n), my_role, bucket, reason],
        )?;
        Ok(())
    })
    .unwrap();
}

fn plan_for(t: &TempDb, minutes: u32) -> SessionPlan {
    plan_review_session_with(&t.db, minutes, SessionOrder::Value, 1.0, NOW).unwrap()
}

fn picked(p: &SessionPlan) -> Vec<String> {
    p.items.iter().map(|i| i.pr_id.clone()).collect()
}

#[test]
fn it_offers_review_work_and_leaves_out_my_fixes_waiting_prs_and_drafts() {
    let mut draft = pr(5, "alice", 10, None);
    draft.is_draft = true;
    let t = temp_db(
        "offer",
        vec![
            pr(1, "alice", 40, None),
            pr(2, "alice", 40, None),
            pr(3, "alice", 40, None),
            pr(4, "alice", 40, None),
            draft,
        ],
        true,
    );
    derive(&t.db, 1, "NEEDS_ME", "REVIEW_REQUESTED", "REVIEWER");
    derive(&t.db, 2, "NEEDS_ME", "CI_FAILING", "AUTHOR");
    derive(&t.db, 3, "WAITING", "AWAITING_REVIEWERS", "AUTHOR");
    derive(&t.db, 4, "NEEDS_ME", "READY_TO_MERGE", "AUTHOR");
    derive(&t.db, 5, "NEEDS_ME", "REVIEW_REQUESTED", "REVIEWER");
    let p = plan_for(&t, 60);
    let got = picked(&p);
    assert!(got.contains(&id(1)) && got.contains(&id(4)), "{got:?}");
    assert!(
        !got.contains(&id(2)) && !got.contains(&id(3)) && !got.contains(&id(5)),
        "{got:?}"
    );
    assert!(p.left_out.is_empty(), "{:?}", p.left_out);
}

#[test]
fn the_stored_file_list_discounts_generated_files() {
    let t = temp_db(
        "files",
        vec![pr(1, "alice", 1100, Some(2)), pr(2, "alice", 1100, Some(2))],
        true,
    );
    derive(&t.db, 1, "NEEDS_ME", "REVIEW_REQUESTED", "REVIEWER");
    derive(&t.db, 2, "NEEDS_ME", "REVIEW_REQUESTED", "REVIEWER");
    t.db.store_pr_files(
        &id(1),
        &[
            PrFileRow {
                path: "pnpm-lock.yaml".into(),
                additions: 1000,
                deletions: 0,
                status: "modified".into(),
            },
            PrFileRow {
                path: "src/a.rs".into(),
                additions: 100,
                deletions: 0,
                status: "modified".into(),
            },
        ],
    )
    .unwrap();
    let p = plan_for(&t, 120);
    let by = |n: i64| p.items.iter().find(|i| i.pr_id == id(n)).unwrap().est_min;
    // PR 1: 100 generated + 100 source = 200 effective lines; PR 2: 1100 raw.
    assert_eq!(by(1), 8.0);
    assert_eq!(by(2), 30.5);
}

#[test]
fn a_truncated_file_list_falls_back_to_the_pr_totals() {
    let t = temp_db("trunc", vec![pr(1, "alice", 400, Some(500))], true);
    derive(&t.db, 1, "NEEDS_ME", "REVIEW_REQUESTED", "REVIEWER");
    t.db.store_pr_files(
        &id(1),
        &[PrFileRow {
            path: "src/a.rs".into(),
            additions: 10,
            deletions: 0,
            status: "modified".into(),
        }],
    )
    .unwrap();
    assert_eq!(plan_for(&t, 60).items[0].est_min, 13.0);
}

#[test]
fn the_longer_a_review_request_has_waited_the_earlier_it_is_planned() {
    let t = temp_db(
        "wait",
        vec![pr(1, "alice", 40, None), pr(2, "alice", 40, None)],
        true,
    );
    derive(&t.db, 1, "NEEDS_ME", "REVIEW_REQUESTED", "REVIEWER");
    derive(&t.db, 2, "NEEDS_ME", "REVIEW_REQUESTED", "REVIEWER");
    t.db.write(|c| {
        for (n, at) in [(1, "2026-11-10T09:00:00Z"), (2, "2026-11-04T09:00:00Z")] {
            c.execute(
                "INSERT INTO pr_event (id, pr_id, kind, actor_login, actor_is_bot, occurred_at)
                 VALUES (?1, ?2, 'REVIEW_REQUESTED', 'alice', 0, ?3)",
                rusqlite::params![format!("e{n}"), id(n), at],
            )?;
        }
        Ok(())
    })
    .unwrap();
    // Same repo, same size: the older request has the higher value and leads.
    assert_eq!(picked(&plan_for(&t, 60)), [id(2), id(1)]);
}

#[test]
fn being_asked_by_name_beats_a_team_request() {
    let t = temp_db(
        "direct",
        vec![pr(1, "alice", 40, None), pr(2, "alice", 40, None)],
        true,
    );
    derive(&t.db, 1, "NEEDS_ME", "REVIEW_REQUESTED", "REVIEWER");
    derive(&t.db, 2, "NEEDS_ME", "REVIEW_REQUESTED", "REVIEWER");
    t.db.write(|c| {
        c.execute(
            "INSERT INTO pr_participant (pr_id, login, role, is_team) VALUES (?1, 'me', 'REVIEW_REQUESTED', 0)",
            [id(2)],
        )?;
        c.execute(
            "INSERT INTO pr_participant (pr_id, login, role, is_team) VALUES (?1, 'acme/core', 'REVIEW_REQUESTED', 1)",
            [id(1)],
        )?;
        Ok(())
    })
    .unwrap();
    let p = plan_for(&t, 60);
    assert_eq!(picked(&p), [id(2), id(1)]);
    assert!(p.items[0].why.iter().any(|w| w == "you were asked by name"));
}

#[test]
fn a_bot_authored_pr_is_estimated_at_half() {
    let t = temp_db(
        "bot",
        vec![
            pr(1, "dependabot[bot]", 400, None),
            pr(2, "alice", 400, None),
        ],
        true,
    );
    derive(&t.db, 1, "NEEDS_ME", "REVIEW_REQUESTED", "REVIEWER");
    derive(&t.db, 2, "NEEDS_ME", "REVIEW_REQUESTED", "REVIEWER");
    let p = plan_for(&t, 120);
    let by = |n: i64| p.items.iter().find(|i| i.pr_id == id(n)).unwrap().est_min;
    assert_eq!(by(1), 6.5);
    assert_eq!(by(2), 13.0);
}

#[test]
fn without_a_stored_viewer_it_says_so() {
    let t = temp_db("noviewer", vec![], false);
    t.db.write(|c| {
        c.execute("DELETE FROM account", [])?;
        Ok(())
    })
    .unwrap();
    assert_eq!(
        plan_review_session_with(&t.db, 30, SessionOrder::Value, 1.0, NOW),
        Err(InboxError::MissingMe)
    );
}

#[test]
fn nothing_waiting_is_an_empty_plan() {
    let t = temp_db("empty", vec![], true);
    let p = plan_for(&t, 30);
    assert!(p.items.is_empty() && p.left_out.is_empty());
}

// --- the estimate shown on inbox rows ---

#[test]
fn inbox_rows_carry_an_estimate_for_review_work_only() {
    let t = temp_db(
        "rows",
        vec![
            pr(1, "alice", 400, None),
            pr(2, "alice", 400, None),
            pr(3, "dependabot[bot]", 400, None),
        ],
        true,
    );
    derive(&t.db, 1, "NEEDS_ME", "REVIEW_REQUESTED", "REVIEWER");
    derive(&t.db, 2, "NEEDS_ME", "CI_FAILING", "AUTHOR");
    derive(&t.db, 3, "NEEDS_ME", "REVIEW_REQUESTED", "REVIEWER");
    let rows = inbox_list_with(&t.db, Bucket::NeedsMe, None).unwrap();
    let est = |n: i64| rows.iter().find(|r| r.node_id == id(n)).unwrap().est_min;
    assert_eq!(est(1), Some(13.0));
    assert_eq!(est(2), None);
    assert_eq!(est(3), Some(6.5));
}

// --- session history and the speed factor (D10) ---

fn result(n: i64, est: f64, actual: f64, done: bool) -> SessionPrResult {
    SessionPrResult {
        pr_id: id(n),
        reason: "REVIEW_REQUESTED".into(),
        est_min: est,
        actual_min: actual,
        done,
    }
}

#[test]
fn recorded_sessions_are_stored_locally() {
    let t = temp_db("record", vec![], true);
    record_review_session_with(
        &t.db,
        "s1",
        &[result(1, 10.0, 12.0, true), result(2, 5.0, 0.0, false)],
        NOW,
    )
    .unwrap();
    let n: i64 =
        t.db.read(|c| Ok(c.query_row("SELECT COUNT(*) FROM review_session_pr", [], |r| r.get(0))?))
            .unwrap();
    assert_eq!(n, 2);
    assert_eq!(
        record_review_session_with(&t.db, "", &[result(1, 10.0, 1.0, true)], NOW),
        Err(InboxError::Database)
    );
}

#[test]
fn history_scales_later_plans_and_keeps_the_unscaled_estimate_for_recording() {
    let t = temp_db("speed", vec![pr(1, "alice", 400, None)], true);
    derive(&t.db, 1, "NEEDS_ME", "REVIEW_REQUESTED", "REVIEWER");
    let before = plan_review_session_with(&t.db, 120, SessionOrder::Value, 1.0, NOW).unwrap();
    assert_eq!(
        (
            before.speed,
            before.items[0].est_min,
            before.items[0].base_min
        ),
        (1.0, 13.0, 13.0)
    );
    // Three reviews that each took 1.5x the estimate: you are 1.5x slower.
    let past: Vec<_> = (11..=13).map(|n| result(n, 10.0, 15.0, true)).collect();
    record_review_session_with(&t.db, "s1", &past, NOW).unwrap();
    let speed = t.db.read(crate::db::review_session::speed_factor).unwrap();
    let after = plan_review_session_with(&t.db, 120, SessionOrder::Value, speed, NOW).unwrap();
    assert!((after.speed - 1.5).abs() < 1e-9);
    assert_eq!(after.items[0].est_min, 19.5);
    // The unscaled figure is what a recorded session should store.
    assert_eq!(after.items[0].base_min, 13.0);
}

#[test]
fn row_estimates_use_your_speed_factor_like_the_plan() {
    let t = temp_db("rowspeed", vec![pr(1, "alice", 400, None)], true);
    derive(&t.db, 1, "NEEDS_ME", "REVIEW_REQUESTED", "REVIEWER");
    let past: Vec<_> = (11..=13).map(|n| result(n, 10.0, 20.0, true)).collect();
    record_review_session_with(&t.db, "s1", &past, NOW).unwrap();
    let rows = inbox_list_with(&t.db, Bucket::NeedsMe, None).unwrap();
    assert_eq!(rows[0].est_min, Some(26.0));
}
