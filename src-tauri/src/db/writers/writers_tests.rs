//! Behavior tests for the my_team and rate_limit_log writers.

use super::*;
use crate::db::{Db, open_in_memory};

fn team(o: &str, s: &str) -> MyTeamRow {
    MyTeamRow {
        org_login: o.into(),
        team_slug: s.into(),
    }
}

fn teams(conn: &Connection) -> Vec<(String, String, String)> {
    let mut st = conn
        .prepare("SELECT org_login, team_slug, refreshed_at FROM my_team ORDER BY 1, 2")
        .unwrap();
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn epoch_conversion_table() {
    for (secs, want) in [
        (0, "1970-01-01T00:00:00Z"),
        (86_399, "1970-01-01T23:59:59Z"),
        (951_782_400, "2000-02-29T00:00:00Z"),
        (1_700_000_000, "2023-11-14T22:13:20Z"),
        (1_794_000_000, "2026-11-06T21:20:00Z"),
        (-1, "1969-12-31T23:59:59Z"),
    ] {
        assert_eq!(epoch_to_iso(secs), want, "{secs}");
    }
}

#[test]
fn replace_my_teams_deletes_missing_inserts_new_and_stamps() {
    let conn = open_in_memory().unwrap();
    replace_my_teams(
        &conn,
        &[team("acme", "a"), team("acme", "b")],
        "2026-01-01T00:00:00Z",
    )
    .unwrap();
    replace_my_teams(
        &conn,
        &[team("acme", "b"), team("beta", "c")],
        "2026-02-01T00:00:00Z",
    )
    .unwrap();
    let got = teams(&conn);
    let ts = "2026-02-01T00:00:00Z".to_string();
    assert_eq!(
        got,
        vec![
            ("acme".into(), "b".into(), ts.clone()),
            ("beta".into(), "c".into(), ts)
        ]
    );
    replace_my_teams(&conn, &[], "x").unwrap();
    assert!(teams(&conn).is_empty());
}

#[test]
fn log_rate_limits_converts_epoch_and_adds_one_row_per_sample() {
    let conn = open_in_memory().unwrap();
    let samples = [
        RateSampleRow {
            resource: "graphql".into(),
            remaining: 4990,
            limit_total: 5000,
            reset_epoch_secs: 1_700_000_000,
        },
        RateSampleRow {
            resource: "core".into(),
            remaining: 10,
            limit_total: 60,
            reset_epoch_secs: 0,
        },
    ];
    log_rate_limits(&conn, &samples, "2026-03-01T00:00:00Z").unwrap();
    log_rate_limits(&conn, &samples[..1], "2026-03-01T00:01:00Z").unwrap();
    let mut st = conn
        .prepare("SELECT sampled_at, resource, remaining, limit_total, reset_at FROM rate_limit_log ORDER BY id")
        .unwrap();
    let rows: Vec<(String, String, i64, i64, String)> = st
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows[0],
        (
            "2026-03-01T00:00:00Z".into(),
            "graphql".into(),
            4990,
            5000,
            "2023-11-14T22:13:20Z".into()
        )
    );
    assert_eq!(rows[1].4, "1970-01-01T00:00:00Z");
}

#[test]
fn writers_fail_on_a_read_connection() {
    let dir = std::env::temp_dir().join(format!("octoloco-wr-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("t.db")).unwrap();
    db.replace_my_teams(&[team("acme", "a")]).unwrap();
    let s = RateSampleRow {
        resource: "core".into(),
        remaining: 1,
        limit_total: 2,
        reset_epoch_secs: 3,
    };
    db.log_rate_limits(std::slice::from_ref(&s)).unwrap();
    assert!(db.read(|c| replace_my_teams(c, &[], "x")).is_err());
    assert!(
        db.read(|c| log_rate_limits(c, std::slice::from_ref(&s), "x"))
            .is_err()
    );
    assert_eq!(db.read(|c| count(c, "my_team")).unwrap(), 1);
    assert_eq!(db.read(|c| count(c, "rate_limit_log")).unwrap(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

fn count(c: &Connection, t: &str) -> DbResult<i64> {
    Ok(c.query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get(0))?)
}

#[test]
fn failed_replace_keeps_old_set_and_old_stamp() {
    let conn = open_in_memory().unwrap();
    replace_my_teams(
        &conn,
        &[team("acme", "a"), team("acme", "b")],
        "2026-01-01T00:00:00Z",
    )
    .unwrap();
    let before = teams(&conn);
    conn.execute_batch(
        "CREATE TEMP TRIGGER boom BEFORE INSERT ON my_team WHEN NEW.team_slug = 'boom'
         BEGIN SELECT RAISE(ABORT, 'boom'); END;",
    )
    .unwrap();
    let r = replace_my_teams(
        &conn,
        &[team("acme", "ok"), team("acme", "boom")],
        "2026-02-01T00:00:00Z",
    );
    assert!(r.is_err());
    assert_eq!(teams(&conn), before);
    assert_eq!(before[0].2, "2026-01-01T00:00:00Z");
}

fn now_secs() -> i64 {
    let d = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    i64::try_from(d.as_secs()).unwrap()
}

fn assert_near_now(stamp: &str, before: i64, after: i64) {
    assert!(
        stamp >= epoch_to_iso(before - 1).as_str() && stamp <= epoch_to_iso(after + 1).as_str(),
        "stamp {stamp} not near now"
    );
}

#[test]
fn db_level_stamps_are_current_time() {
    let dir = std::env::temp_dir().join(format!("octoloco-st-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("t.db")).unwrap();
    let before = now_secs();
    db.replace_my_teams(&[team("acme", "a")]).unwrap();
    db.log_rate_limits(&[RateSampleRow {
        resource: "core".into(),
        remaining: 1,
        limit_total: 2,
        reset_epoch_secs: 3,
    }])
    .unwrap();
    let after = now_secs();
    let refreshed: String = db
        .read(|c| Ok(c.query_row("SELECT refreshed_at FROM my_team", [], |r| r.get(0))?))
        .unwrap();
    let sampled: String = db
        .read(|c| Ok(c.query_row("SELECT sampled_at FROM rate_limit_log", [], |r| r.get(0))?))
        .unwrap();
    assert_near_now(&refreshed, before, after);
    assert_near_now(&sampled, before, after);
    let _ = std::fs::remove_dir_all(&dir);
}
