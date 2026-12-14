//! Multi-account: each PR is judged as the account that owns its org. The
//! fixture is two accounts, `tom` (the primary, the `me` row) and `tom-work`
//! (an extra), each with one org, one repo and one open PR. Accounts stay at
//! `enabled = 0` unless a test turns the extra one on.

use super::*;

fn two_accounts() -> Connection {
    let conn = open_in_memory().unwrap();
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'tom'), (2, 'tom-work');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme'), (2, 2, 'corp');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'r', 'acme/r'), (2, 2, 'r', 'corp/r');
         INSERT INTO pull_request (node_id, repo_id, number, title, url, author_login, state,
             created_at, remote_updated_at, summary_fetched_at)
           VALUES ('PR1', 1, 1, 't', 'u', 'tom', 'OPEN', 't', 't', 't'),
                  ('PR2', 2, 1, 't', 'u', 'tom-work', 'OPEN', 't', 't', 't');
         INSERT INTO pr_derived (pr_id, my_role, bucket, reason, computed_at)
           VALUES ('PR1', 'AUTHOR', 'NEEDS_ME', 'CI_FAILING', 't'),
                  ('PR2', 'AUTHOR', 'NEEDS_ME', 'CI_FAILING', 't');
         INSERT INTO pr_local_state (pr_id, disposition, handled_until)
           VALUES ('PR1', 'DONE', '2026-01-02T00:00:00Z'), ('PR2', 'DONE', '2026-01-02T00:00:00Z');",
    )
    .unwrap();
    conn
}

fn enable_work(conn: &Connection) {
    conn.execute(
        "UPDATE account SET enabled = 1 WHERE login = 'tom-work'",
        [],
    )
    .unwrap();
}

fn event(conn: &Connection, id: &str, pr: &str, actor: &str) {
    conn.execute(
        "INSERT INTO pr_event (id, pr_id, kind, actor_login, actor_is_bot, occurred_at)
         VALUES (?1, ?2, 'COMMENT', ?3, 0, '2026-02-01T00:00:00Z')",
        rusqlite::params![id, pr, actor],
    )
    .unwrap();
}

fn visible(conn: &mut Connection) -> Vec<String> {
    inbox_ids_on_writer(conn, "tom").unwrap()
}

#[test]
fn an_extra_account_is_me_for_its_own_prs_only() {
    let mut conn = two_accounts();
    enable_work(&conn);
    // tom comments on both: that is "me" activity on PR1, but someone else's on PR2.
    event(&conn, "E1", "PR1", "tom");
    event(&conn, "E2", "PR2", "tom");
    assert_eq!(visible(&mut conn), vec!["PR2".to_string()]);
    // tom-work comments on both: the other way round.
    event(&conn, "E3", "PR1", "tom-work");
    event(&conn, "E4", "PR2", "tom-work");
    assert_eq!(
        visible(&mut conn),
        vec!["PR1".to_string(), "PR2".to_string()]
    );
}

#[test]
fn a_disabled_extra_account_is_judged_as_the_one_me() {
    let mut conn = two_accounts();
    // Not enabled: every PR uses the me row ("tom"), exactly as with one account.
    event(&conn, "E1", "PR1", "tom");
    event(&conn, "E2", "PR2", "tom");
    assert!(visible(&mut conn).is_empty());
}

#[test]
fn authorship_in_the_view_follows_the_owning_account() {
    let mut conn = two_accounts();
    enable_work(&conn);
    conn.execute("UPDATE pr_local_state SET disposition = 'INBOX'", [])
        .unwrap();
    inbox_ids_on_writer(&mut conn, "tom").unwrap();
    let mut rows: Vec<(String, i64)> = conn
        .prepare("SELECT node_id, me_is_author FROM v_inbox ORDER BY node_id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    rows.sort();
    assert_eq!(rows, vec![("PR1".into(), 1), ("PR2".into(), 1)]);
    // Without the extra account on, PR2 (authored by tom-work) is not mine.
    conn.execute("UPDATE account SET enabled = 0", []).unwrap();
    let pr2: i64 = conn
        .query_row(
            "SELECT me_is_author FROM v_inbox WHERE node_id = 'PR2'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(pr2, 0);
}

#[test]
fn derived_roles_use_each_prs_own_account() {
    let conn = two_accounts();
    let now = "2026-03-01T00:00:00Z";
    let ids = vec!["PR1".to_string(), "PR2".to_string()];
    let role = |c: &Connection, id: &str| -> String {
        c.query_row(
            "SELECT my_role FROM pr_derived WHERE pr_id = ?1",
            [id],
            |r| r.get(0),
        )
        .unwrap()
    };
    // Extra account off: PR2 is authored by someone else as far as `tom` knows.
    crate::inbox::store::recompute_derived(&conn, &ids, "tom", now).unwrap();
    assert_eq!(role(&conn, "PR1"), "AUTHOR");
    assert_ne!(role(&conn, "PR2"), "AUTHOR");
    // Extra account on: PR2 is judged as tom-work, its author.
    enable_work(&conn);
    crate::inbox::store::recompute_derived(&conn, &ids, "tom", now).unwrap();
    assert_eq!(role(&conn, "PR1"), "AUTHOR");
    assert_eq!(role(&conn, "PR2"), "AUTHOR");
}
