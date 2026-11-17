//! D5 / S7 (#28): v_inbox compares `me`, authors, participants and muted
//! bots case-insensitively; the schema refuses BLOB and over-long logins.

use super::*;

/// One open PR, marked DONE with a watermark, so only new activity by
/// someone other than `me` (and not a muted bot) brings it back.
fn seed(conn: &Connection) {
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'tom');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'r', 'acme/r');
         INSERT INTO pull_request (node_id, repo_id, number, title, url, author_login, state,
             created_at, remote_updated_at, summary_fetched_at)
           VALUES ('PR1', 1, 1, 't', 'u', 'TOM', 'OPEN', 't', 't', 't');
         INSERT INTO pr_derived (pr_id, my_role, bucket, reason, computed_at)
           VALUES ('PR1', 'AUTHOR', 'NEEDS_ME', 'CI_FAILING', 't');
         INSERT INTO pr_local_state (pr_id, disposition, handled_until)
           VALUES ('PR1', 'DONE', '2026-01-02T00:00:00Z');",
    )
    .unwrap();
}

fn add_event(conn: &Connection, id: &str, actor: &str, is_bot: i64) {
    conn.execute(
        "INSERT INTO pr_event (id, pr_id, kind, actor_login, actor_is_bot, occurred_at)
         VALUES (?1, 'PR1', 'COMMENT', ?2, ?3, '2026-02-01T00:00:00Z')",
        rusqlite::params![id, actor, is_bot],
    )
    .unwrap();
}

fn set_muted(conn: &Connection, json: &str) {
    conn.execute(
        "INSERT INTO setting (key, value) VALUES ('muted_bots', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [json],
    )
    .unwrap();
}

fn visible(conn: &mut Connection, me: &str) -> bool {
    inbox_ids_on_writer(conn, me)
        .unwrap()
        .contains(&"PR1".to_string())
}

fn insert_participant(conn: &Connection, login: &str, role: &str, is_team: i64) -> bool {
    conn.execute(
        "INSERT INTO pr_participant (pr_id, login, role, is_team) VALUES ('PR1', ?1, ?2, ?3)",
        rusqlite::params![login, role, is_team],
    )
    .is_ok()
}

// --- S7 clause 1 (#28): a muted bot is muted whatever the case of its login ---

#[test]
fn s7_c1_muted_bot_matches_any_case() {
    // (actor on the event, muted_bots entry, should resurface)
    let cases = [
        ("Dependabot[bot]", "[\"dependabot[bot]\"]", false),
        ("dependabot[bot]", "[\"Dependabot[bot]\"]", false),
        ("DEPENDABOT[BOT]", "[\"dependabot[bot]\"]", false),
        ("dependabot[bot]", "[\"dependabot[bot]\"]", false),
        // An unmuted bot, any case, still resurfaces.
        ("Renovate[bot]", "[\"dependabot[bot]\"]", true),
        ("renovate[bot]", "[]", true),
    ];
    for (actor, muted, want) in cases {
        let mut conn = open_in_memory().unwrap();
        seed(&conn);
        set_muted(&conn, muted);
        add_event(&conn, "E1", actor, 1);
        assert_eq!(
            visible(&mut conn, "tom"),
            want,
            "actor {actor} muted {muted}"
        );
    }
}

#[test]
fn s7_c1_muted_bot_mixed_case_only_mutes_that_bot() {
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    set_muted(&conn, "[\"Dependabot[bot]\"]");
    add_event(&conn, "E1", "dependabot[bot]", 1);
    assert!(!visible(&mut conn, "tom"));
    add_event(&conn, "E2", "Alice", 0);
    assert!(visible(&mut conn, "tom"));
}

// --- S7 clause 2 (#28): me matches participant and author logins case-insensitively ---

#[test]
fn s7_c2_own_activity_in_any_case_does_not_resurface() {
    for (actor, me) in [("Tom", "tom"), ("tom", "Tom"), ("TOM", "tOm")] {
        let mut conn = open_in_memory().unwrap();
        seed(&conn);
        add_event(&conn, "E1", actor, 0);
        assert!(!visible(&mut conn, me), "actor {actor} is me {me}");
    }
    // Someone else still brings it back.
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    add_event(&conn, "E1", "Tomas", 0);
    assert!(visible(&mut conn, "tom"));
}

fn me_flags(conn: &mut Connection, me: &str) -> (i64, i64) {
    let tx = conn.transaction().unwrap();
    set_me(&tx, me).unwrap();
    let flags = tx
        .query_row(
            "SELECT me_is_author, me_is_participant FROM v_inbox WHERE node_id = 'PR1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    tx.commit().unwrap();
    flags
}

#[test]
fn s7_c2_me_matches_author_and_participant_any_case() {
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    // INBOX so the row is listed regardless of activity.
    conn.execute("UPDATE pr_local_state SET disposition = 'INBOX'", [])
        .unwrap();
    // author_login keeps display case ("TOM"); the participant is stored folded.
    assert!(insert_participant(&conn, "tom", "AUTHOR", 0));
    assert_eq!(me_flags(&mut conn, "Tom"), (1, 1));
    assert_eq!(me_flags(&mut conn, "tom"), (1, 1));
    assert_eq!(me_flags(&mut conn, "TOM"), (1, 1));
    assert_eq!(me_flags(&mut conn, "tomas"), (0, 0));
    // Participant only (someone else authored it): still me, any case.
    conn.execute_batch(
        "DELETE FROM pr_participant;
         UPDATE pull_request SET author_login = 'Alice';",
    )
    .unwrap();
    assert!(insert_participant(&conn, "tom", "REVIEWER", 0));
    assert_eq!(me_flags(&mut conn, "tOM"), (0, 1));
    assert_eq!(me_flags(&mut conn, "ALICE"), (1, 0));
    // A NULL author is not me.
    conn.execute("UPDATE pull_request SET author_login = NULL", [])
        .unwrap();
    assert_eq!(me_flags(&mut conn, "tom"), (0, 1));
}

// --- S7 clause 3 (#28): BLOB and over-long logins are refused by the schema ---

#[test]
fn s7_c3_blob_login_is_refused() {
    let conn = open_in_memory().unwrap();
    seed(&conn);
    let blobs: [&[u8]; 4] = [b"bob", b"BOB", b"bo\0b", b"bo\x07b"];
    for b in blobs {
        let ok = conn
            .execute(
                "INSERT INTO pr_participant (pr_id, login, role, is_team)
                 VALUES ('PR1', ?1, 'AUTHOR', 0)",
                rusqlite::params![b],
            )
            .is_ok();
        assert!(!ok, "blob login {b:?} was stored");
    }
    // Raw SQL blob literals are refused too.
    assert!(
        conn.execute(
            "INSERT INTO pr_participant (pr_id, login, role, is_team)
             VALUES ('PR1', X'626F62', 'AUTHOR', 0)",
            [],
        )
        .is_err()
    );
    let n: i64 = conn
        .query_row("SELECT count(*) FROM pr_participant", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
    // The same login as text is fine.
    assert!(insert_participant(&conn, "bob", "AUTHOR", 0));
}

#[test]
fn s7_c3_over_long_login_is_refused() {
    let conn = open_in_memory().unwrap();
    seed(&conn);
    let user39 = "a".repeat(39);
    let bot44 = format!("{}[bot]", "a".repeat(39));
    let team140 = format!("{}/{}", "o".repeat(39), "s".repeat(100));
    assert!(insert_participant(&conn, &user39, "AUTHOR", 0));
    assert!(insert_participant(&conn, &bot44, "MENTIONED", 0));
    assert!(insert_participant(&conn, &team140, "REVIEW_REQUESTED", 1));
    // One past each cap is refused.
    assert!(!insert_participant(&conn, &"a".repeat(45), "REVIEWER", 0));
    assert!(!insert_participant(
        &conn,
        &format!("{}[bot]", "a".repeat(40)),
        "REVIEWER",
        0
    ));
    let team141 = format!("{}/{}", "o".repeat(39), "s".repeat(101));
    assert!(!insert_participant(&conn, &team141, "REVIEW_REQUESTED", 1));
}

#[test]
fn s7_c3_each_login_part_is_capped_like_rust() {
    let conn = open_in_memory().unwrap();
    seed(&conn);
    // A plain (non-bot) user login is capped at 39, not at the bot's 44.
    for n in [40, 42, 44] {
        assert!(
            !insert_participant(&conn, &"a".repeat(n), "REVIEWER", 0),
            "plain {n}-char user login was stored"
        );
    }
    // A team's org is capped at 39 even when the whole login is short.
    let org40 = format!("{}/s", "o".repeat(40));
    assert!(!insert_participant(&conn, &org40, "REVIEW_REQUESTED", 1));
    let org120 = format!("{}/s", "o".repeat(120));
    assert!(!insert_participant(&conn, &org120, "REVIEW_REQUESTED", 1));
    // A slug past 100 is refused even with a short org.
    let slug101 = format!("o/{}", "s".repeat(101));
    assert!(!insert_participant(&conn, &slug101, "REVIEW_REQUESTED", 1));
    // The boundaries themselves are accepted.
    assert!(insert_participant(&conn, &"b".repeat(39), "REVIEWER", 0));
    let bot = format!("{}[bot]", "c".repeat(39));
    assert!(insert_participant(&conn, &bot, "REVIEWER", 0));
    let org39 = format!("{}/s", "o".repeat(39));
    assert!(insert_participant(&conn, &org39, "REVIEW_REQUESTED", 1));
    let slug100 = format!("o/{}", "s".repeat(100));
    assert!(insert_participant(&conn, &slug100, "REVIEW_REQUESTED", 1));
    assert!(!insert_participant(
        &conn,
        &"a".repeat(10_000),
        "REVIEWER",
        0
    ));
}

#[test]
fn s7_c3_migration_keeps_valid_rows_and_drops_blob_and_over_long() {
    let mut conn = Connection::open_in_memory().unwrap();
    configure(&conn).unwrap();
    migrations().to_version(&mut conn, 4).unwrap();
    seed(&conn);
    let long_user = "a".repeat(60);
    let plain40 = "p".repeat(40);
    let bot44 = format!("{}[bot]", "b".repeat(39));
    let org40 = format!("{}/s", "o".repeat(40));
    let slug101 = format!("o/{}", "s".repeat(101));
    conn.execute_batch(&format!(
        "INSERT INTO pr_participant (pr_id, login, role, is_team) VALUES
           ('PR1', 'bob', 'AUTHOR', 0),
           ('PR1', 'bob', 'REVIEWER', 0),
           ('PR1', 'dependabot[bot]', 'MENTIONED', 0),
           ('PR1', 'acme/core', 'REVIEW_REQUESTED', 1),
           ('PR1', X'636172', 'ASSIGNEE', 0),
           ('PR1', '{long_user}', 'MENTIONED', 0),
           ('PR1', '{plain40}', 'MENTIONED', 0),
           ('PR1', '{bot44}', 'MENTIONED', 0),
           ('PR1', '{org40}', 'REVIEW_REQUESTED', 1),
           ('PR1', '{slug101}', 'REVIEW_REQUESTED', 1);"
    ))
    .unwrap();
    // 0004 let the blob and the over-long logins in.
    let before: i64 = conn
        .query_row("SELECT count(*) FROM pr_participant", [], |r| r.get(0))
        .unwrap();
    assert_eq!(before, 10);
    migrate(&mut conn).unwrap();
    let rows: Vec<(String, String, i64)> = conn
        .prepare("SELECT login, role, is_team FROM pr_participant ORDER BY login, role")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let s = |a: &str, b: &str, t: i64| (a.to_string(), b.to_string(), t);
    assert_eq!(
        rows,
        vec![
            s("acme/core", "REVIEW_REQUESTED", 1),
            // A 39 + "[bot]" login is within the caps and is kept.
            s(&bot44, "MENTIONED", 0),
            s("bob", "AUTHOR", 0),
            s("bob", "REVIEWER", 0),
            s("dependabot[bot]", "MENTIONED", 0),
        ]
    );
    // Index and cascade survive the rebuild; the NOCASE key still folds case.
    let idx: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE name = 'idx_participant_login'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(idx, 1);
    assert!(conn
        .execute(
            "INSERT INTO pr_participant (pr_id, login, role, is_team) VALUES ('PR1', 'BOB', 'AUTHOR', 0)",
            [],
        )
        .is_err());
    conn.execute("DELETE FROM pull_request", []).unwrap();
    let n: i64 = conn
        .query_row("SELECT count(*) FROM pr_participant", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
}

// ===================== #33: muted_bots edge cases (D5, I3) =====================

/// A null-actor event on the seeded DONE PR.
fn add_null_actor_event(conn: &Connection, id: &str) {
    conn.execute(
        "INSERT INTO pr_event (id, pr_id, kind, actor_login, actor_is_bot, occurred_at)
         VALUES (?1, 'PR1', 'COMMIT_PUSHED', NULL, 0, '2026-02-01T00:00:00Z')",
        [id],
    )
    .unwrap();
}

// --- D5 clause 1 (#33): a null or non-string muted_bots entry is ignored ---

#[test]
fn d5_c1_null_entry_does_not_stop_other_events_resurfacing() {
    for muted in [
        "[null]",
        "[null, \"dependabot[bot]\"]",
        "[1, true, {\"a\": \"alice\"}, [\"alice\"], \"dependabot[bot]\"]",
    ] {
        let mut conn = open_in_memory().unwrap();
        seed(&conn);
        set_muted(&conn, muted);
        add_event(&conn, "E1", "alice", 0);
        assert!(
            visible(&mut conn, "tom"),
            "alice's comment hidden by {muted}"
        );
    }
    // A number is not a login: [1] does not mute the (valid) login "1".
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    set_muted(&conn, "[1]");
    add_event(&conn, "E1", "1", 0);
    assert!(visible(&mut conn, "tom"));
    // The string entries next to a null still mute their bot.
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    set_muted(&conn, "[null, \"dependabot[bot]\"]");
    add_event(&conn, "E1", "Dependabot[bot]", 1);
    assert!(!visible(&mut conn, "tom"));
}

#[test]
fn d5_c1_setting_that_is_not_an_array_mutes_nothing_and_does_not_fail() {
    for muted in ["oops", "\"alice\"", "{\"a\": \"alice\"}", "null", "42"] {
        let mut conn = open_in_memory().unwrap();
        seed(&conn);
        set_muted(&conn, muted);
        add_event(&conn, "E1", "alice", 0);
        assert!(visible(&mut conn, "tom"), "setting {muted}");
    }
}

// --- D5 clause 2 (#33): muted entries with surrounding spaces still mute their bot ---

#[test]
fn d5_c2_padded_entries_mute_the_bot_they_name() {
    for muted in [
        "[\" dependabot[bot]\"]",
        "[\"dependabot[bot]  \"]",
        "[\"  Dependabot[bot] \"]",
        "[\"\\tdependabot[bot]\\n\"]",
        "[\"\\r\\ndependabot[bot]\\r\\n\"]",
    ] {
        let mut conn = open_in_memory().unwrap();
        seed(&conn);
        set_muted(&conn, muted);
        add_event(&conn, "E1", "dependabot[bot]", 1);
        assert!(!visible(&mut conn, "tom"), "{muted} did not mute");
    }
    // Trimming does not widen the match: a padded entry mutes only its bot,
    // and a blank entry mutes nobody.
    for (muted, actor) in [
        ("[\" dependabot[bot] \"]", "renovate[bot]"),
        ("[\"   \"]", "alice"),
        ("[\"\"]", "alice"),
    ] {
        let mut conn = open_in_memory().unwrap();
        seed(&conn);
        set_muted(&conn, muted);
        add_event(&conn, "E1", actor, 1);
        assert!(visible(&mut conn, "tom"), "{muted} hid {actor}");
    }
}

// --- D5 clause 3 (#33): an event with no actor is not suppressed by muted_bots ---

#[test]
fn d5_c3_null_actor_event_resurfaces_whatever_is_muted() {
    for muted in [
        "[]",
        "[\"dependabot[bot]\"]",
        "[\"ci-bot\", \"renovate[bot]\"]",
        "[null]",
        "[\"\"]",
        "[\" \"]",
    ] {
        let mut conn = open_in_memory().unwrap();
        seed(&conn);
        set_muted(&conn, muted);
        add_null_actor_event(&conn, "E1");
        assert!(visible(&mut conn, "tom"), "null actor hidden by {muted}");
    }
}

#[test]
fn d5_c3_blank_entries_do_not_hide_empty_actor_events() {
    // An event whose actor is '' is not muted by an entry that trims to ''.
    for muted in ["[\"\"]", "[\"  \"]", "[\"\\t\\r\\n \"]"] {
        let mut conn = open_in_memory().unwrap();
        seed(&conn);
        set_muted(&conn, muted);
        add_event(&conn, "E1", "", 0);
        assert!(visible(&mut conn, "tom"), "empty actor hidden by {muted}");
        // The settings reader agrees: nothing is muted.
        assert!(crate::settings::load(&conn).unwrap().muted_bots.is_empty());
    }
    // Blanks beside a real entry: the real bot stays muted, '' does not.
    let mut conn = open_in_memory().unwrap();
    seed(&conn);
    set_muted(&conn, "[\"\", \"  \", \"dependabot[bot]\", \" \"]");
    add_event(&conn, "E1", "Dependabot[bot]", 1);
    assert!(!visible(&mut conn, "tom"));
    add_event(&conn, "E2", "", 0);
    assert!(visible(&mut conn, "tom"));
}

// --- D5 clause 2 (#33): the view and settings.rs trim exactly the same characters ---

#[test]
fn d5_c2_view_and_settings_reader_agree_on_every_padding_class() {
    // (padding, trimmed by both layers?)
    let pads: [(&str, bool); 12] = [
        (" ", true),
        ("\t", true),
        ("\n", true),
        ("\r", true),
        (" \t\r\n", true),
        ("\u{a0}", false),   // NBSP
        ("\u{b}", false),    // vertical tab
        ("\u{c}", false),    // form feed
        ("\u{2003}", false), // em space
        ("\u{3000}", false), // ideographic space
        ("\u{feff}", false), // BOM / zero-width no-break space
        ("\u{85}", false),   // next line
    ];
    for (pad, trimmed) in pads {
        for entry in [
            format!("{pad}dependabot[bot]"),
            format!("dependabot[bot]{pad}"),
            format!("{pad}dependabot[bot]{pad}"),
        ] {
            let mut conn = open_in_memory().unwrap();
            seed(&conn);
            set_muted(&conn, &serde_json::to_string(&vec![&entry]).unwrap());
            add_event(&conn, "E1", "dependabot[bot]", 1);
            let view_mutes = !visible(&mut conn, "tom");
            let reader_mutes = crate::settings::load(&conn)
                .unwrap()
                .muted_bots
                .iter()
                .any(|b| b.eq_ignore_ascii_case("dependabot[bot]"));
            assert_eq!(view_mutes, reader_mutes, "layers disagree on {entry:?}");
            assert_eq!(view_mutes, trimmed, "entry {entry:?}");
        }
    }
}

// --- D5 clauses 1-3 (#33): differential test against the 0005 view on a rich dataset ---

/// The 0005 view, recreated beside the live one as `v_inbox_0005`.
fn create_0005_view(conn: &Connection) {
    let sql = include_str!("../../migrations/0005_inbox_me_nocase.sql");
    let at = sql.find("CREATE VIEW v_inbox AS").unwrap();
    conn.execute_batch(&sql[at..].replacen(
        "CREATE VIEW v_inbox AS",
        "CREATE VIEW v_inbox_0005 AS",
        1,
    ))
    .unwrap();
}

/// Many PRs in every disposition, with events by me (any case), people,
/// bots (any case), and no one, before and after the watermark.
fn rich_seed(conn: &Connection) {
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'tom');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'r', 'acme/r');
         INSERT INTO repo (id, org_id, name, full_name, is_ignored) VALUES (2, 1, 'i', 'acme/i', 1);",
    )
    .unwrap();
    let actors: [Option<&str>; 9] = [
        Some("Tom"),
        Some("alice"),
        Some("Dependabot[bot]"),
        Some("dependabot[bot]"),
        Some("renovate[bot]"),
        Some("CI-BOT"),
        Some(" alice"),
        None,
        Some("bob"),
    ];
    let kinds = ["COMMENT", "COMMIT_PUSHED", "MERGED", "REVIEW"];
    let dispositions = [
        ("DONE", None),
        ("INBOX", None),
        ("SNOOZED", Some("2999-01-01T00:00:00Z")),
        ("SNOOZED", Some("2000-01-01T00:00:00Z")),
        ("DONE", None),
    ];
    let mut seed: u64 = 0x33;
    let mut next = |n: usize| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 33) as usize) % n
    };
    for i in 0..60 {
        let pr = format!("P{i:02}");
        let repo = if i % 17 == 16 { 2 } else { 1 };
        let state = if i % 13 == 12 { "MERGED" } else { "OPEN" };
        conn.execute(
            "INSERT INTO pull_request (node_id, repo_id, number, title, url, author_login, state,
                 created_at, remote_updated_at, summary_fetched_at)
             VALUES (?1, ?2, ?3, 't', 'u', ?4, ?5, 't', 't', 't')",
            rusqlite::params![pr, repo, i as i64, ["TOM", "alice", "bob"][i % 3], state],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO pr_derived (pr_id, my_role, bucket, reason, computed_at)
             VALUES (?1, 'REVIEWER', ?2, 'X', 't')",
            rusqlite::params![pr, if i % 11 == 10 { "IGNORED" } else { "NEEDS_ME" }],
        )
        .unwrap();
        let (disp, until) = dispositions[i % dispositions.len()];
        conn.execute(
            "INSERT INTO pr_local_state (pr_id, disposition, snoozed_until, handled_until)
             VALUES (?1, ?2, ?3, '2026-01-02T00:00:00Z')",
            rusqlite::params![pr, disp, until],
        )
        .unwrap();
        if i % 4 == 0 {
            conn.execute(
                "INSERT INTO pr_participant (pr_id, login, role) VALUES (?1, 'tom', 'REVIEWER')",
                [&pr],
            )
            .unwrap();
        }
        for k in 0..(1 + next(3)) {
            let at = if next(4) == 0 {
                "2026-01-01T00:00:00Z" // before the watermark
            } else {
                "2026-02-01T00:00:00Z"
            };
            conn.execute(
                "INSERT INTO pr_event (id, pr_id, kind, actor_login, actor_is_bot, occurred_at)
                 VALUES (?1, ?2, ?3, ?4, 0, ?5)",
                rusqlite::params![
                    format!("{pr}-{k}"),
                    pr,
                    kinds[next(kinds.len())],
                    actors[next(actors.len())],
                    at
                ],
            )
            .unwrap();
        }
    }
}

/// Every column of every row, rendered, ordered by node id.
fn view_rows(conn: &Connection, view: &str) -> Vec<String> {
    let mut stmt = conn
        .prepare(&format!("SELECT * FROM {view} ORDER BY node_id"))
        .unwrap();
    let cols = stmt.column_count();
    stmt.query_map([], |r| {
        let vals: Vec<rusqlite::types::Value> =
            (0..cols).map(|c| r.get(c)).collect::<Result<_, _>>()?;
        Ok(format!("{vals:?}"))
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

fn set_me_raw(conn: &Connection, me: &str) {
    conn.execute(
        "INSERT INTO me (id, login) VALUES (1, ?1)
         ON CONFLICT(id) DO UPDATE SET login = excluded.login",
        [me],
    )
    .unwrap();
}

/// The 0005 view on the same data, with the setting replaced by its clean
/// equivalent and null actors replaced by an unmuted stranger: what the
/// fixed view must equal. Rolled back afterwards.
fn old_view_on_clean(conn: &mut Connection, clean_muted: &str) -> Vec<String> {
    let tx = conn.transaction().unwrap();
    set_muted(&tx, clean_muted);
    tx.execute(
        "UPDATE pr_event SET actor_login = 'zz-nobody' WHERE actor_login IS NULL",
        [],
    )
    .unwrap();
    let rows = view_rows(&tx, "v_inbox_0005");
    tx.rollback().unwrap();
    rows
}

#[test]
fn d5_differential_against_0005_view() {
    let mut conn = open_in_memory().unwrap();
    rich_seed(&conn);
    create_0005_view(&conn);
    // Same 19 columns in the same order.
    let names = |v: &str| -> Vec<String> {
        let stmt = conn.prepare(&format!("SELECT * FROM {v}")).unwrap();
        stmt.column_names().map(|s| s.to_string()).collect()
    };
    assert_eq!(names("v_inbox"), names("v_inbox_0005"));
    assert_eq!(names("v_inbox").len(), 19);

    // (setting as stored, its clean equivalent, does 0005 get it wrong here?)
    let cases: [(&str, &str, bool); 12] = [
        ("[]", "[]", false),
        ("[\"dependabot[bot]\"]", "[\"dependabot[bot]\"]", true),
        (
            "[\"CI-BOT\", \"renovate[bot]\"]",
            "[\"ci-bot\", \"renovate[bot]\"]",
            true,
        ),
        ("[null]", "[]", true),
        ("[null, \"dependabot[bot]\"]", "[\"dependabot[bot]\"]", true),
        ("[1, true, [\"bob\"], \"ci-bot\"]", "[\"ci-bot\"]", true),
        (
            "[\" Dependabot[bot] \", \"\\tci-bot\\n\"]",
            "[\"dependabot[bot]\", \"ci-bot\"]",
            true,
        ),
        ("[\"   \"]", "[]", true),
        ("[\"\"]", "[]", true),
        ("{\"a\": \"bob\"}", "[]", true),
        ("\"bob\"", "[]", true),
        ("[\"alice\"]", "[\"alice\"]", true),
    ];
    let mut differed = 0;
    for me in ["tom", "TOM", "alice"] {
        set_me_raw(&conn, me);
        for (stored, clean, buggy) in cases {
            set_muted(&conn, stored);
            let new = view_rows(&conn, "v_inbox");
            assert!(!new.is_empty());
            assert_eq!(
                new,
                old_view_on_clean(&mut conn, clean),
                "me {me}, muted {stored}"
            );
            // With no null actors and a clean setting the two views agree exactly.
            if stored == clean {
                let tx = conn.transaction().unwrap();
                tx.execute("DELETE FROM pr_event WHERE actor_login IS NULL", [])
                    .unwrap();
                assert_eq!(
                    view_rows(&tx, "v_inbox"),
                    view_rows(&tx, "v_inbox_0005"),
                    "clean case me {me}, muted {stored}"
                );
                tx.rollback().unwrap();
            }
            if buggy {
                let old = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    view_rows(&conn, "v_inbox_0005")
                }));
                if old.map_or(true, |o| o != new) {
                    differed += 1;
                }
            }
        }
    }
    // The dataset really exercises the bugs the fix is about.
    assert!(differed >= 20, "only {differed} cases differ from 0005");
}
