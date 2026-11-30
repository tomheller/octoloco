//! N11 (#188): the retention job runs at app start and every 24 hours, and
//! the schedule calls the same pass as the manual path.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::retention_schedule::*;
use crate::commands::triggers::Sleeper;
use crate::db::Db;

/// Records what the schedule did, in order.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<String>>>);

impl Log {
    fn push(&self, event: &str) {
        self.0.lock().unwrap().push(event.to_string());
    }
    fn events(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}

/// Allows `remaining` sleeps, then tells the schedule to stop.
struct FakeSleeper {
    log: Log,
    remaining: Mutex<u32>,
}

impl Sleeper for FakeSleeper {
    async fn sleep(&self, d: Duration) -> bool {
        self.log.push(&format!("sleep {}", d.as_secs()));
        let mut left = self.remaining.lock().unwrap();
        if *left == 0 {
            return false;
        }
        *left -= 1;
        true
    }
}

#[tokio::test]
async fn n11_runs_once_at_start_then_again_every_24_hours() {
    let log = Log::default();
    let job_log = log.clone();
    let sleeper = FakeSleeper {
        log: log.clone(),
        remaining: Mutex::new(2),
    };

    run_daily(
        move || {
            job_log.push("job");
            Ok(Default::default())
        },
        sleeper,
    )
    .await;

    assert_eq!(
        log.events(),
        vec![
            "job",
            "sleep 86400",
            "job",
            "sleep 86400",
            "job",
            "sleep 86400",
        ]
    );
    assert_eq!(RETENTION_EVERY, Duration::from_secs(86_400));
}

fn tempfile_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "octoloco-retention-sched-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test]
async fn n11_scheduled_pass_is_the_manual_pass() {
    let dir = tempfile_dir();
    let db = Arc::new(Db::open(&dir.join("s.db")).unwrap());
    db.write(|c| {
        c.execute_batch(
            "INSERT INTO account (id, login) VALUES (1, 'me');
             INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
             INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'w', 'acme/w');
             INSERT INTO pull_request (node_id, repo_id, number, title, url, state,
                 created_at, remote_updated_at, closed_at, merged_at, summary_fetched_at)
             VALUES ('old', 1, 1, 't', 'https://github.com/acme/w/pull/1', 'CLOSED',
                 '2019-01-01T00:00:00Z', '2019-01-02T00:00:00Z', '2019-01-02T00:00:00Z',
                 NULL, '2019-01-02T00:00:00Z');",
        )?;
        Ok(())
    })
    .unwrap();

    // The start pass, run through the schedule, removes the stale PR.
    let scheduled = Arc::new(Mutex::new(None));
    let slot = Arc::clone(&scheduled);
    let job_db = Arc::clone(&db);
    run_daily(
        move || {
            let report = run_retention_pass(&job_db)?;
            *slot.lock().unwrap() = Some(report);
            Ok(report)
        },
        FakeSleeper {
            log: Log::default(),
            remaining: Mutex::new(0),
        },
    )
    .await;

    let report = scheduled.lock().unwrap().unwrap();
    assert_eq!(report.prs_deleted, 1);
    // A manual pass afterwards finds nothing left to remove.
    assert_eq!(run_retention_pass(&db).unwrap().prs_deleted, 0);
    let _ = std::fs::remove_dir_all(&dir);
}
