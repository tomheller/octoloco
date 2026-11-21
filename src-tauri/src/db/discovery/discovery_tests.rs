//! S7: discovery upserts are idempotent, update in place, and keep team
//! review requests distinct from user ones.

use super::*;
use crate::db::open_in_memory;

const T1: &str = "2026-03-01T00:00:00Z";
const T2: &str = "2026-03-02T00:00:00Z";

fn seed_org(conn: &Connection) {
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'alice');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');",
    )
    .unwrap();
}

fn repo(node: &str, name: &str) -> RepoRow {
    RepoRow {
        node_id: node.into(),
        name: name.into(),
        full_name: format!("acme/{name}"),
        default_branch: Some("main".into()),
        is_archived: false,
    }
}

fn user(login: &str, role: UserRole) -> ParticipantRow {
    ParticipantRow::User {
        login: login.into(),
        role,
    }
}

fn team(org: &str, slug: &str) -> ParticipantRow {
    ParticipantRow::TeamReviewRequest {
        org: org.into(),
        slug: slug.into(),
    }
}

fn label(name: &str, color: &str) -> LabelRow {
    LabelRow {
        name: name.into(),
        color: Some(color.into()),
    }
}

fn pr(node: &str, repo_node: &str, number: i64) -> PrRow {
    PrRow {
        node_id: node.into(),
        repo_node_id: repo_node.into(),
        number,
        title: format!("title {number}"),
        body: Some("body".into()),
        url: format!("https://github.com/acme/r/pull/{number}"),
        author_login: Some("bob".into()),
        state: "OPEN".into(),
        is_draft: false,
        head_ref: Some("feat".into()),
        head_sha: Some("aaa".into()),
        base_ref: Some("main".into()),
        review_decision: Some("REVIEW_REQUIRED".into()),
        mergeable: Some("MERGEABLE".into()),
        merge_state_status: Some("CLEAN".into()),
        ci_state: Some("SUCCESS".into()),
        additions: Some(1),
        deletions: Some(2),
        changed_files: Some(3),
        created_at: "2026-01-01T00:00:00Z".into(),
        remote_updated_at: "2026-02-01T00:00:00Z".into(),
        closed_at: None,
        merged_at: None,
        participants: vec![
            user("bob", UserRole::Author),
            user("alice", UserRole::ReviewRequested),
            team("acme", "core"),
        ],
        labels: vec![label("bug", "ff0000"), label("ui", "00ff00")],
    }
}

fn batch() -> DiscoveryBatch {
    DiscoveryBatch {
        repos: vec![repo("R1", "r"), repo("R2", "s")],
        prs: vec![pr("PR1", "R1", 1), pr("PR2", "R2", 7)],
    }
}

const TABLES: [&str; 8] = [
    "repo",
    "pull_request",
    "pr_participant",
    "label",
    "pr_label",
    "review",
    "pr_derived",
    "pr_local_state",
];

fn counts(conn: &Connection) -> Vec<(&'static str, i64)> {
    TABLES
        .iter()
        .map(|t| {
            let n = conn
                .query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get(0))
                .unwrap();
            (*t, n)
        })
        .collect()
}

fn participants(conn: &Connection, pr: &str) -> Vec<(String, String, i64)> {
    let mut st = conn
        .prepare(
            "SELECT login, role, is_team FROM pr_participant WHERE pr_id = ?1 ORDER BY 1, 2, 3",
        )
        .unwrap();
    st.query_map([pr], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

fn pr_labels(conn: &Connection, pr: &str) -> Vec<(String, Option<String>)> {
    let mut st = conn
        .prepare(
            "SELECT l.name, l.color FROM pr_label pl JOIN label l ON l.id = pl.label_id
             WHERE pl.pr_id = ?1 ORDER BY 1",
        )
        .unwrap();
    st.query_map([pr], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

fn s(v: &str) -> String {
    v.to_string()
}

/// Rows other writers own: a review, derived state, a detail-sync reviewer.
fn add_children(conn: &Connection) {
    conn.execute_batch(
        "INSERT INTO review (id, pr_id, author_login, state) VALUES ('RV1', 'PR1', 'carol', 'APPROVED');
         INSERT INTO pr_derived (pr_id, my_role, bucket, reason, computed_at)
           VALUES ('PR1', 'REVIEWER', 'NEEDS_ME', 'REVIEW_REQUESTED', 't');
         INSERT INTO pr_participant (pr_id, login, role, is_team) VALUES ('PR1', 'carol', 'REVIEWER', 0);
         UPDATE pull_request SET detail_fetched_at = 'D' WHERE node_id = 'PR1';
         UPDATE repo SET is_ignored = 1, local_path = '/src/r' WHERE node_id = 'R1';",
    )
    .unwrap();
}

// --- S7 clause 1: same batch twice keeps row counts ---
/// #17 clause 1: same batch twice keeps row counts.
#[test]
fn clause_1_same_batch_twice_leaves_counts_unchanged() {
    let conn = open_in_memory().unwrap();
    seed_org(&conn);
    upsert_discovery(&conn, 1, &batch(), T1).unwrap();
    add_children(&conn);
    let before = counts(&conn);
    assert_eq!(
        before,
        vec![
            ("repo", 2),
            ("pull_request", 2),
            ("pr_participant", 7),
            ("label", 4),
            ("pr_label", 4),
            ("review", 1),
            ("pr_derived", 1),
            ("pr_local_state", 0),
        ]
    );
    for _ in 0..3 {
        upsert_discovery(&conn, 1, &batch(), T2).unwrap();
        assert_eq!(counts(&conn), before);
    }
}

// --- S7 clause 1: changed fields update in place ---
/// #17 clause 1: changed fields update in place.
#[test]
fn clause_1_changed_batch_updates_fields_in_place() {
    let conn = open_in_memory().unwrap();
    seed_org(&conn);
    upsert_discovery(&conn, 1, &batch(), T1).unwrap();
    add_children(&conn);

    let mut b = batch();
    b.repos[0].default_branch = Some("trunk".into());
    b.repos[0].is_archived = true;
    let p = &mut b.prs[0];
    p.title = "renamed".into();
    p.head_sha = Some("bbb".into());
    p.state = "MERGED".into();
    p.merged_at = Some("2026-02-03T00:00:00Z".into());
    p.is_draft = true;
    p.additions = None;
    p.participants = vec![
        user("bob", UserRole::Author),
        user("dave", UserRole::Assignee),
        team("acme", "web"),
    ];
    p.labels = vec![label("bug", "0000ff")];
    upsert_discovery(&conn, 1, &b, T2).unwrap();

    type PrFields = (
        String,
        String,
        String,
        Option<String>,
        i64,
        Option<i64>,
        String,
        Option<String>,
    );
    let row: PrFields = conn
        .query_row(
            "SELECT title, head_sha, state, merged_at, is_draft, additions, summary_fetched_at,
                    detail_fetched_at
             FROM pull_request WHERE node_id = 'PR1'",
            [],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(
        row,
        (
            s("renamed"),
            s("bbb"),
            s("MERGED"),
            Some(s("2026-02-03T00:00:00Z")),
            1,
            None,
            s(T2),
            Some(s("D"))
        )
    );
    assert_eq!(
        participants(&conn, "PR1"),
        vec![
            (s("acme/web"), s("REVIEW_REQUESTED"), 1),
            (s("bob"), s("AUTHOR"), 0),
            (s("carol"), s("REVIEWER"), 0), // detail-sync row kept
            (s("dave"), s("ASSIGNEE"), 0),
        ]
    );
    assert_eq!(pr_labels(&conn, "PR1"), vec![(s("bug"), Some(s("0000ff")))]);
    // Children owned by other writers survive the in-place update.
    let kept: (i64, i64) = conn
        .query_row(
            "SELECT (SELECT count(*) FROM review WHERE pr_id = 'PR1'),
                    (SELECT count(*) FROM pr_derived WHERE pr_id = 'PR1')",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(kept, (1, 1));
    let repo: (Option<String>, i64, i64, Option<String>, Option<String>) = conn
        .query_row(
            "SELECT default_branch, is_archived, is_ignored, local_path, last_seen_at
             FROM repo WHERE node_id = 'R1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .unwrap();
    assert_eq!(
        repo,
        (Some(s("trunk")), 1, 1, Some(s("/src/r")), Some(s(T2)))
    );
    // PR2 is untouched by PR1's changes.
    assert_eq!(participants(&conn, "PR2").len(), 3);
    assert_eq!(pr_labels(&conn, "PR2").len(), 2);
}

// --- S7 clause 3: team requests distinct from user requests ---
/// #17 clause 3: team requests stored distinct from user requests.
#[test]
fn clause_3_team_requests_are_stored_distinct_from_user_requests() {
    let conn = open_in_memory().unwrap();
    seed_org(&conn);
    let mut b = batch();
    // A user and a team that share a name, plus a user named like the org.
    b.prs[0].participants = vec![
        user("core", UserRole::ReviewRequested),
        team("acme", "core"),
        user("acme", UserRole::ReviewRequested),
    ];
    upsert_discovery(&conn, 1, &b, T1).unwrap();
    assert_eq!(
        participants(&conn, "PR1"),
        vec![
            (s("acme"), s("REVIEW_REQUESTED"), 0),
            (s("acme/core"), s("REVIEW_REQUESTED"), 1),
            (s("core"), s("REVIEW_REQUESTED"), 0),
        ]
    );
    let users: Vec<String> = conn
        .prepare(
            "SELECT login FROM pr_participant
             WHERE pr_id = 'PR1' AND role = 'REVIEW_REQUESTED' AND is_team = 0 ORDER BY 1",
        )
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(users, vec![s("acme"), s("core")]);
}

#[test]
fn hostile_participants_are_refused_and_roll_back() {
    let cases: [(&str, ParticipantRow); 9] = [
        (
            "user with slash poses as team",
            user("acme/core", UserRole::ReviewRequested),
        ),
        ("empty user", user("", UserRole::Author)),
        ("blank user", user("   ", UserRole::Assignee)),
        ("padded user", user(" bob", UserRole::Author)),
        ("empty slug", team("acme", "")),
        ("empty org", team("", "core")),
        ("slug with slash", team("acme", "core/x")),
        ("org with slash", team("a/b", "core")),
        ("padded slug", team("acme", "core ")),
    ];
    for (name, bad) in cases {
        let conn = open_in_memory().unwrap();
        seed_org(&conn);
        let mut b = batch();
        b.prs[1].participants.push(bad);
        let r = upsert_discovery(&conn, 1, &b, T1);
        assert!(
            matches!(r, Err(DbError::InvalidParticipant { .. })),
            "{name}: {r:?}"
        );
        let n: i64 = conn
            .query_row(
                "SELECT (SELECT count(*) FROM repo) + (SELECT count(*) FROM pull_request)
                      + (SELECT count(*) FROM pr_participant) + (SELECT count(*) FROM label)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 0, "{name}: partial batch was kept");
    }
}

#[test]
fn schema_refuses_mixed_up_participant_rows() {
    let conn = open_in_memory().unwrap();
    seed_org(&conn);
    upsert_discovery(&conn, 1, &batch(), T1).unwrap();
    for (login, role, is_team) in [
        ("acme/core", "REVIEW_REQUESTED", 0), // user row shaped as a team
        ("core", "REVIEW_REQUESTED", 1),      // team row without org
        ("acme/core", "AUTHOR", 1),           // a team cannot author
        ("/core", "REVIEW_REQUESTED", 1),
        ("acme/", "REVIEW_REQUESTED", 1),
        ("a/b/c", "REVIEW_REQUESTED", 1),
        ("", "AUTHOR", 0),
        ("bob", "AUTHOR", 2),
    ] {
        let r = conn.execute(
            "INSERT INTO pr_participant (pr_id, login, role, is_team) VALUES ('PR2', ?1, ?2, ?3)",
            params![login, role, is_team],
        );
        assert!(r.is_err(), "accepted {login:?} {role} {is_team}");
    }
}

#[test]
fn unknown_repo_and_bad_state_roll_back_the_whole_batch() {
    let mut unknown = batch();
    unknown.prs[1].repo_node_id = "NOPE".into();
    let mut bad_state = batch();
    bad_state.prs[1].state = "OPEN'); DELETE FROM pr_local_state; --".into();
    for (name, b) in [("unknown repo", unknown), ("bad state", bad_state)] {
        let conn = open_in_memory().unwrap();
        seed_org(&conn);
        upsert_discovery(&conn, 1, &batch(), T1).unwrap();
        let before = counts(&conn);
        let mut changed = b.clone();
        changed.prs[0].title = "should not land".into();
        assert!(upsert_discovery(&conn, 1, &changed, T2).is_err(), "{name}");
        assert_eq!(counts(&conn), before, "{name}");
        let title: String = conn
            .query_row(
                "SELECT title FROM pull_request WHERE node_id='PR1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(title, "title 1", "{name}");
    }
    let conn = open_in_memory().unwrap();
    seed_org(&conn);
    let mut b = batch();
    b.prs[0].repo_node_id = "NOPE".into();
    assert!(matches!(
        upsert_discovery(&conn, 1, &b, T1),
        Err(DbError::UnknownRepo { .. })
    ));
}

#[test]
fn hostile_text_is_stored_verbatim() {
    let conn = open_in_memory().unwrap();
    seed_org(&conn);
    let mut b = batch();
    let evil = "x'); DROP TABLE pr_local_state; --\u{0}\u{202e}🐙";
    b.prs[0].title = evil.into();
    b.prs[0].body = Some(evil.into());
    b.prs[0].labels = vec![label(evil, "'; --")];
    upsert_discovery(&conn, 1, &b, T1).unwrap();
    upsert_discovery(&conn, 1, &b, T2).unwrap();
    let title: String = conn
        .query_row(
            "SELECT title FROM pull_request WHERE node_id='PR1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(title, evil);
    assert_eq!(pr_labels(&conn, "PR1"), vec![(s(evil), Some(s("'; --")))]);
    let n: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE name = 'pr_local_state'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 1);
}

#[test]
fn duplicates_within_a_batch_collapse() {
    let conn = open_in_memory().unwrap();
    seed_org(&conn);
    let mut b = batch();
    b.repos.push(repo("R1", "r"));
    b.prs[0].participants = vec![team("acme", "core"), team("acme", "core")];
    b.prs[0].labels = vec![label("bug", "111111"), label("bug", "222222")];
    let dup = b.prs[0].clone();
    b.prs.push(dup);
    upsert_discovery(&conn, 1, &b, T1).unwrap();
    assert_eq!(
        participants(&conn, "PR1"),
        vec![(s("acme/core"), s("REVIEW_REQUESTED"), 1)]
    );
    assert_eq!(pr_labels(&conn, "PR1"), vec![(s("bug"), Some(s("222222")))]);
    let repos: i64 = conn
        .query_row("SELECT count(*) FROM repo", [], |r| r.get(0))
        .unwrap();
    assert_eq!(repos, 2);
}

#[test]
fn repo_rename_and_adoption_keep_one_row() {
    let conn = open_in_memory().unwrap();
    seed_org(&conn);
    // A repo added by hand before discovery knew its node id.
    conn.execute(
        "INSERT INTO repo (id, org_id, name, full_name, is_ignored) VALUES (9, 1, 'r', 'acme/r', 1)",
        [],
    )
    .unwrap();
    upsert_discovery(&conn, 1, &batch(), T1).unwrap();
    let adopted: (i64, i64) = conn
        .query_row(
            "SELECT id, is_ignored FROM repo WHERE node_id = 'R1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(adopted, (9, 1));
    // R1 renamed to "s" while R2 (which held "s") is renamed away in the same batch.
    let mut b = batch();
    b.repos = vec![repo("R1", "s"), repo("R2", "t")];
    upsert_discovery(&conn, 1, &b, T2).unwrap();
    let names: Vec<(String, String)> = conn
        .prepare("SELECT node_id, name FROM repo ORDER BY node_id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(names, vec![(s("R1"), s("s")), (s("R2"), s("t"))]);
}

/// Total rows across the tables a discovery batch writes.
fn batch_rows(conn: &Connection) -> i64 {
    conn.query_row(
        "SELECT (SELECT count(*) FROM repo) + (SELECT count(*) FROM pull_request)
              + (SELECT count(*) FROM pr_participant) + (SELECT count(*) FROM label)
              + (SELECT count(*) FROM pr_label)",
        [],
        |r| r.get(0),
    )
    .unwrap()
}

/// Upserts a fresh batch with `bad` added to PR2 and asserts it is
/// refused as an invalid participant with nothing kept.
fn assert_refused_and_rolled_back(name: &str, bad: ParticipantRow) {
    let conn = open_in_memory().unwrap();
    seed_org(&conn);
    let mut b = batch();
    b.prs[1].participants.push(bad);
    let r = upsert_discovery(&conn, 1, &b, T1);
    assert!(
        matches!(r, Err(DbError::InvalidParticipant { .. })),
        "{name}: {r:?}"
    );
    assert_eq!(batch_rows(&conn), 0, "{name}: partial batch was kept");
}

// --- S7 clause 1 (#23): a login with NUL or any control character is refused and the batch rolls back ---

#[test]
fn s7_c1_nul_in_login_is_refused_and_batch_rolls_back() {
    for (name, bad) in [
        ("NUL mid user", user("bo\0b", UserRole::Author)),
        ("NUL end user", user("bob\0", UserRole::Assignee)),
        ("NUL start user", user("\0bob", UserRole::ReviewRequested)),
        ("NUL in team org", team("ac\0me", "core")),
        ("NUL in team slug", team("acme", "co\0re")),
        ("NUL in bot", user("dependabot\0[bot]", UserRole::Author)),
    ] {
        assert_refused_and_rolled_back(name, bad);
    }
}

#[test]
fn s7_c1_every_control_character_in_login_is_refused() {
    let controls = (0u32..0x20)
        .chain(std::iter::once(0x7f))
        .chain(0x80..0xa0)
        .filter_map(char::from_u32);
    for c in controls {
        let n = c as u32;
        assert_refused_and_rolled_back(
            &format!("U+{n:04X} in user"),
            user(&format!("bo{c}b"), UserRole::Author),
        );
        assert_refused_and_rolled_back(
            &format!("U+{n:04X} in slug"),
            team("acme", &format!("co{c}re")),
        );
    }
}

#[test]
fn s7_c1_refused_login_keeps_earlier_stored_state() {
    let conn = open_in_memory().unwrap();
    seed_org(&conn);
    upsert_discovery(&conn, 1, &batch(), T1).unwrap();
    let before = counts(&conn);
    let mut b = batch();
    b.prs[0].title = "should not land".into();
    b.prs[1]
        .participants
        .push(user("ev\0il", UserRole::Assignee));
    assert!(upsert_discovery(&conn, 1, &b, T2).is_err());
    assert_eq!(counts(&conn), before);
    let title: String = conn
        .query_row(
            "SELECT title FROM pull_request WHERE node_id='PR1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(title, "title 1");
    let nul: i64 = conn
        .query_row(
            "SELECT count(*) FROM pr_participant WHERE length(CAST(login AS BLOB)) <> length(login)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(nul, 0);
}

// --- S7 clause 2 (#23): logins differing only in case are stored as one participant ---

#[test]
fn s7_c2_case_variants_in_one_batch_are_one_participant() {
    let conn = open_in_memory().unwrap();
    seed_org(&conn);
    let mut b = batch();
    b.prs[0].participants = vec![
        user("Bob", UserRole::Author),
        user("bob", UserRole::Author),
        user("BOB", UserRole::ReviewRequested),
        user("bob", UserRole::ReviewRequested),
        team("ACME", "Core"),
        team("acme", "core"),
    ];
    upsert_discovery(&conn, 1, &b, T1).unwrap();
    assert_eq!(
        participants(&conn, "PR1"),
        vec![
            (s("acme/core"), s("REVIEW_REQUESTED"), 1),
            (s("bob"), s("AUTHOR"), 0),
            (s("bob"), s("REVIEW_REQUESTED"), 0),
        ]
    );
}

#[test]
fn s7_c2_case_change_across_syncs_is_idempotent_and_unions_roles() {
    let conn = open_in_memory().unwrap();
    seed_org(&conn);
    let mut first = batch();
    first.prs[0].participants = vec![user("Bob", UserRole::Author)];
    upsert_discovery(&conn, 1, &first, T1).unwrap();
    // Detail sync wrote a reviewer row for the same person, lower-cased.
    conn.execute(
        "INSERT INTO pr_participant (pr_id, login, role, is_team) VALUES ('PR1', 'bob', 'REVIEWER', 0)",
        [],
    )
    .unwrap();
    let mut second = batch();
    second.prs[0].participants = vec![user("bob", UserRole::Author)];
    upsert_discovery(&conn, 1, &second, T2).unwrap();
    upsert_discovery(&conn, 1, &first, T2).unwrap();
    assert_eq!(
        participants(&conn, "PR1"),
        vec![(s("bob"), s("AUTHOR"), 0), (s("bob"), s("REVIEWER"), 0)]
    );
    let people: i64 = conn
        .query_row(
            "SELECT count(DISTINCT login) FROM pr_participant WHERE pr_id = 'PR1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(people, 1);
}

#[test]
fn s7_c2_schema_key_folds_case_for_other_writers() {
    let conn = open_in_memory().unwrap();
    seed_org(&conn);
    upsert_discovery(&conn, 1, &batch(), T1).unwrap();
    // A raw writer cannot store a second, differently-cased bob.
    let r = conn.execute(
        "INSERT INTO pr_participant (pr_id, login, role, is_team) VALUES ('PR1', 'Bob', 'AUTHOR', 0)",
        [],
    );
    assert!(r.is_err(), "schema stored Bob next to bob");
    // Lookups by any casing find the one row.
    let n: i64 = conn
        .query_row(
            "SELECT count(*) FROM pr_participant WHERE pr_id = 'PR1' AND login = 'BoB'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 1);
}

// --- S7 clause 3 (#23): the login guard is an allow-list of the GitHub login alphabet ---

#[test]
fn s7_c3_github_login_alphabet_is_accepted() {
    let conn = open_in_memory().unwrap();
    seed_org(&conn);
    let max = "a".repeat(39);
    let mut b = batch();
    b.prs[0].participants = vec![
        user("a", UserRole::Author),
        user("Z9", UserRole::Assignee),
        user("octo-cat-42", UserRole::Assignee),
        user(&max, UserRole::Assignee),
        user("dependabot[bot]", UserRole::ReviewRequested),
        user("renovate-app[bot]", UserRole::ReviewRequested),
        team("my-org", "web_team-2"),
    ];
    upsert_discovery(&conn, 1, &b, T1).unwrap();
    let logins: Vec<String> = participants(&conn, "PR1")
        .into_iter()
        .map(|(l, _, _)| l)
        .collect();
    assert_eq!(
        logins,
        vec![
            s("a"),
            max,
            s("dependabot[bot]"),
            s("my-org/web_team-2"),
            s("octo-cat-42"),
            s("renovate-app[bot]"),
            s("z9"),
        ]
    );
}

#[test]
fn s7_c3_characters_outside_the_alphabet_are_refused() {
    // None of these is a control character, whitespace or '/', so a
    // refuse-list of those would let them through; the allow-list does not.
    let users = [
        "bob.smith",
        "bob_smith_x",
        "bob+1",
        "bob@x",
        "b'ob",
        "b\"ob",
        "bob;",
        "b%b",
        "b*b",
        "b(b)",
        "b<b>",
        "b\\b",
        "b`b",
        "b~b",
        "b!b",
        "b=b",
        "b,b",
        "b:b",
        "b?b",
        "b#b",
        "bob]",
        "[bot]",
        "bob[bot",
        "bob[BOT]x",
        "bob[bot][bot]",
        "bób",
        "bob\u{202e}",
        "bob\u{200b}",
        "Ｂob",
        "🐙",
        "-bob",
        "bob-",
        "bo--b",
    ];
    for login in users {
        assert_refused_and_rolled_back(login, user(login, UserRole::Author));
    }
    let too_long = "a".repeat(40);
    assert_refused_and_rolled_back("40 chars", user(&too_long, UserRole::Author));
    for (org, slug) in [
        ("ac.me", "core"),
        ("acme", "co.re"),
        ("acme", "-core"),
        ("acme", "_core"),
        ("ac_me", "core"),
        ("acme[bot]", "core"),
        ("acme", "core[bot]"),
        ("acmé", "core"),
    ] {
        assert_refused_and_rolled_back(&format!("{org}/{slug}"), team(org, slug));
    }
}

#[test]
fn s7_c3_schema_refuses_logins_outside_the_alphabet() {
    let conn = open_in_memory().unwrap();
    seed_org(&conn);
    upsert_discovery(&conn, 1, &batch(), T1).unwrap();
    for login in [
        "bo\u{0}b", "bo\u{1}b", "bob.x", "bób", "bob ", "Carol", "x[bot]y",
    ] {
        let r = conn.execute(
            "INSERT INTO pr_participant (pr_id, login, role, is_team) VALUES ('PR2', ?1, 'MENTIONED', 0)",
            [login],
        );
        assert!(r.is_err(), "schema accepted {login:?}");
    }
    conn.execute(
        "INSERT INTO pr_participant (pr_id, login, role, is_team) VALUES ('PR2', 'carol[bot]', 'MENTIONED', 0)",
        [],
    )
    .unwrap();
}

fn stored_total(conn: &Connection) -> Option<i64> {
    conn.query_row(
        "SELECT changed_files FROM pull_request WHERE node_id = 'PR1'",
        [],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn u9_upsert_without_changed_files_keeps_the_stored_total() {
    let conn = open_in_memory().unwrap();
    seed_org(&conn);
    upsert_discovery(&conn, 1, &batch(), T1).unwrap();
    assert_eq!(stored_total(&conn), Some(3));
    conn.execute(
        "UPDATE pull_request SET changed_files = 250 WHERE node_id = 'PR1'",
        [],
    )
    .unwrap();
    let mut b = batch();
    for p in &mut b.prs {
        p.changed_files = None;
    }
    upsert_discovery(&conn, 1, &b, T2).unwrap();
    assert_eq!(stored_total(&conn), Some(250));
}

#[test]
fn u9_upsert_with_changed_files_replaces_the_stored_total() {
    let conn = open_in_memory().unwrap();
    seed_org(&conn);
    upsert_discovery(&conn, 1, &batch(), T1).unwrap();
    let mut b = batch();
    b.prs[0].changed_files = Some(42);
    upsert_discovery(&conn, 1, &b, T2).unwrap();
    assert_eq!(stored_total(&conn), Some(42));
}
