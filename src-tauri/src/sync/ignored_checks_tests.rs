// S25: a sync leaves ignored checks out of a red PR's CI state.
use std::sync::Mutex;

use serde_json::{Value, json};

use super::*;
use crate::gh::error::GhError;

struct Gh {
    checks: Result<(), ()>,
    lookups: Mutex<usize>,
}

impl GhClient for Gh {
    async fn auth_status(&self) -> Result<String, GhError> {
        Err(GhError::Forbidden("unused".into()))
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        Err(GhError::Forbidden("unused".into()))
    }
    async fn graphql(&self, _q: &str, vars: &[(&str, &str)]) -> Result<Value, GhError> {
        *self.lookups.lock().unwrap() += 1;
        assert_eq!(vars, [("id0", "PR_red")]);
        self.checks.map_err(|()| GhError::Parse("down".into()))?;
        Ok(
            json!({"data": {"p0": {"commits": {"nodes": [{"commit": {"statusCheckRollup": {"contexts": {
            "pageInfo": {"hasNextPage": false},
            "nodes": [{"__typename": "CheckRun", "name": "owners", "status": "COMPLETED",
                "conclusion": "FAILURE"}]}}}}]}}}}),
        )
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        Err(GhError::Forbidden("unused".into()))
    }
    async fn my_teams(&self, _page: u32) -> Result<Value, GhError> {
        Err(GhError::Forbidden("unused".into()))
    }
}

fn row(id: &str, ci: &str) -> PrRow {
    let found = serde_json::from_value(json!({"data": {"search": {
        "pageInfo": {"hasNextPage": false, "endCursor": null},
        "nodes": [{"id": id, "number": 1, "title": "t", "url": "https://github.com/a/b/pull/1",
            "state": "OPEN", "isDraft": false, "createdAt": "2026-12-01T00:00:00Z",
            "updatedAt": "2026-12-01T00:00:00Z", "author": {"login": "a"},
            "repository": {"id": "R_1", "name": "b", "owner": {"login": "a"}},
            "labels": {"nodes": []}, "reviewRequests": {"nodes": []}}]}}}))
    .unwrap();
    let p = parse_page(&found).unwrap().prs.remove(0);
    let ids = node_ids(&p).unwrap();
    PrRow {
        ci_state: Some(ci.into()),
        ..pr_row(&p, &ids)
    }
}

async fn states(tag: &str, ignored: &str, checks: Result<(), ()>) -> (Vec<Option<String>>, usize) {
    let t = crate::sync::detail_test_support::temp_db(tag);
    let db = &t.db;
    db.write(|c| {
        let mut s = crate::settings::load(c)?;
        s.ignored_checks = vec![ignored.to_string()];
        crate::settings::save(c, &s)
    })
    .unwrap();
    let gh = Gh {
        checks,
        lookups: Mutex::new(0),
    };
    let mut batch = DiscoveryBatch {
        prs: vec![row("PR_green", "SUCCESS"), row("PR_red", "FAILURE")],
        ..Default::default()
    };
    leave_out_ignored_checks(&gh, db, &mut batch).await.unwrap();
    let n = *gh.lookups.lock().unwrap();
    (batch.prs.into_iter().map(|p| p.ci_state).collect(), n)
}

fn both(a: &str, b: &str) -> Vec<Option<String>> {
    vec![Some(a.into()), Some(b.into())]
}

#[tokio::test]
async fn s25_only_red_prs_are_looked_up_and_an_ignored_check_turns_them_green() {
    assert_eq!(
        states("s25-on", "owners", Ok(())).await,
        (both("SUCCESS", "SUCCESS"), 1)
    );
    // Nothing ignored: no extra call at all.
    assert_eq!(
        states("s25-off", "  ", Ok(())).await,
        (both("SUCCESS", "FAILURE"), 0)
    );
}

#[tokio::test]
async fn s25_a_failed_lookup_keeps_githubs_answer() {
    assert_eq!(
        states("s25-down", "owners", Err(())).await,
        (both("SUCCESS", "FAILURE"), 1)
    );
}
