//! N11 (#175): the retention job deletes old closed/merged PRs and orphaned
//! local state, keeps open and recent ones, and defaults to 30 days.

use rusqlite::Connection;

use super::retention::*;
use crate::db::open_in_memory;

const NOW: &str = "2026-11-29T12:00:00Z";

fn seed() -> Connection {
    let conn = open_in_memory().unwrap();
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'me');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'w', 'acme/w');",
    )
    .unwrap();
    conn
}

fn pr(
    conn: &Connection,
    id: &str,
    n: i64,
    state: &str,
    closed_at: Option<&str>,
    merged_at: Option<&str>,
) {
    conn.execute(
        "INSERT INTO pull_request (node_id, repo_id, number, title, url, state,
             created_at, remote_updated_at, closed_at, merged_at, summary_fetched_at)
         VALUES (?1, 1, ?2, 't', 'https://github.com/acme/w/pull/1', ?3,
             '2025-01-01T00:00:00Z', '2025-01-02T00:00:00Z', ?4, ?5, '2025-01-02T00:00:00Z')",
        rusqlite::params![id, n, state, closed_at, merged_at],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO pr_local_state (pr_id, pinned) VALUES (?1, 1)",
        [id],
    )
    .unwrap();
}

fn ids(conn: &Connection, table: &str, col: &str) -> Vec<String> {
    let mut s = conn
        .prepare(&format!("SELECT {col} FROM {table} ORDER BY {col}"))
        .unwrap();
    s.query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn n11_c1_deletes_closed_and_merged_prs_older_than_retention_days() {
    let mut conn = seed();
    pr(
        &conn,
        "old-closed",
        1,
        "CLOSED",
        Some("2026-10-01T00:00:00Z"),
        None,
    );
    pr(
        &conn,
        "old-merged",
        2,
        "MERGED",
        Some("2026-10-01T00:00:00Z"),
        Some("2026-10-01T00:00:00Z"),
    );
    pr(&conn, "keep-open", 3, "OPEN", None, None);
    // An orphaned local-state row with no PR at all is removed too.
    conn.execute("INSERT INTO pr_local_state (pr_id) VALUES ('ghost')", [])
        .unwrap();

    for id in ["old-closed", "keep-open"] {
        conn.execute("INSERT INTO pr_review (pr_id) VALUES (?1)", [id])
            .unwrap();
        conn.execute(
            "INSERT INTO pr_file_viewed (pr_id, path, blob, viewed_at) VALUES (?1, 'a', 'b', 't')",
            [id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO review_draft (pr_id, path, anchor, body, created_at, updated_at)
             VALUES (?1, 'a', '\"File\"', 'b', 't', 't')",
            [id],
        )
        .unwrap();
    }

    let report = run_retention(&mut conn, NOW, 30).unwrap();

    assert_eq!(ids(&conn, "pr_review", "pr_id"), vec!["keep-open"]);
    assert_eq!(ids(&conn, "pr_file_viewed", "pr_id"), vec!["keep-open"]);
    assert_eq!(ids(&conn, "review_draft", "pr_id"), vec!["keep-open"]);
    assert_eq!(report.prs_deleted, 2);
    assert_eq!(report.local_state_deleted, 3);
    assert_eq!(ids(&conn, "pull_request", "node_id"), vec!["keep-open"]);
    assert_eq!(ids(&conn, "pr_local_state", "pr_id"), vec!["keep-open"]);
}

#[test]
fn n11_c2_keeps_open_prs_and_recently_closed_ones() {
    let mut conn = seed();
    // Open PRs stay however old they are.
    pr(&conn, "ancient-open", 1, "OPEN", None, None);
    // Closed 29 days ago: inside a 30-day window.
    pr(
        &conn,
        "recent-closed",
        2,
        "CLOSED",
        Some("2026-10-31T12:00:00Z"),
        None,
    );
    // Merged 10 days ago.
    pr(
        &conn,
        "recent-merged",
        3,
        "MERGED",
        Some("2026-11-19T00:00:00Z"),
        Some("2026-11-19T00:00:00Z"),
    );
    // Closed 31 days ago: outside, so it alone goes.
    pr(
        &conn,
        "old-closed",
        4,
        "CLOSED",
        Some("2026-10-29T12:00:00Z"),
        None,
    );

    let report = run_retention(&mut conn, NOW, 30).unwrap();

    assert_eq!(report.prs_deleted, 1);
    assert_eq!(
        ids(&conn, "pull_request", "node_id"),
        vec!["ancient-open", "recent-closed", "recent-merged"]
    );
    assert_eq!(
        ids(&conn, "pr_local_state", "pr_id"),
        vec!["ancient-open", "recent-closed", "recent-merged"]
    );
    // A second pass changes nothing.
    assert_eq!(
        run_retention(&mut conn, NOW, 30).unwrap(),
        RetentionReport::default()
    );
}

#[test]
fn n11_c3_retention_days_defaults_to_30_and_persists() {
    let conn = open_in_memory().unwrap();
    assert_eq!(DEFAULT_RETENTION_DAYS, 30);
    assert_eq!(load_retention_days(&conn).unwrap(), 30);

    save_retention_days(&conn, 7).unwrap();
    save_retention_days(&conn, 14).unwrap();
    assert_eq!(load_retention_days(&conn).unwrap(), 14);

    conn.execute(
        "UPDATE setting SET value = 'oops' WHERE key = ?1",
        [RETENTION_DAYS_KEY],
    )
    .unwrap();
    assert_eq!(load_retention_days(&conn).unwrap(), 30);
}

#[test]
fn n11_c3_stored_retention_days_drive_the_db_pass() {
    let dir = tempfile_dir();
    let db = crate::db::Db::open(&dir.join("r.db")).unwrap();
    db.write(|c| {
        c.execute_batch(
            "INSERT INTO account (id, login) VALUES (1, 'me');
             INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
             INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'w', 'acme/w');",
        )?;
        pr(
            c,
            "closed-10d",
            1,
            "CLOSED",
            Some("2026-11-19T12:00:00Z"),
            None,
        );
        Ok(())
    })
    .unwrap();
    // Default 30 days keeps it.
    assert_eq!(run_retention_with(&db, NOW).unwrap().prs_deleted, 0);
    // A stored 7-day window removes it.
    db.write(|c| save_retention_days(c, 7)).unwrap();
    assert_eq!(run_retention_with(&db, NOW).unwrap().prs_deleted, 1);
    let _ = std::fs::remove_dir_all(&dir);
}

fn tempfile_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "octoloco-retention-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
