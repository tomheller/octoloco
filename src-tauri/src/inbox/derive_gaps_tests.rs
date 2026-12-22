//! I1, I2 (#59): the derive/inbox test gaps the #8 review found: the
//! APPROVED condition of READY_TO_MERGE, the thread-root fallback for a
//! NULL root author, the settings reaching derive through `load_me`, and
//! the state / ignored-repo filters of the inbox queries for pinned PRs.

use rusqlite::Connection;

use super::derive::{Me, Pr, Reason, Review, Role, Thread, ThreadComment, derive};
use super::query::{InboxBucket, InboxCounts, InboxFilter, inbox_counts, inbox_list};
use super::store::{load_me, recompute_derived};
use crate::db::open_in_memory;

const T1: &str = "2026-11-10T01:00:00Z";
const T2: &str = "2026-11-10T02:00:00Z";
const T3: &str = "2026-11-10T03:00:00Z";
const NOW: &str = "2026-11-12T00:00:00Z";
/// Four days before NOW: stale at 3 days, not at the default 7.
const OLD: &str = "2026-11-08T00:00:00Z";
const HEAD: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn me() -> Me {
    Me {
        login: "tom".into(),
        teams: Vec::new(),
        muted_bots: Vec::new(),
        stale_days: 7,
    }
}

fn open_pr(author: &str) -> Pr {
    Pr {
        author_login: Some(author.into()),
        state: "OPEN".into(),
        is_draft: false,
        head_sha: Some(HEAD.into()),
        review_decision: None,
        mergeable: Some("MERGEABLE".into()),
        merge_state_status: None,
        ci_state: None,
        created_at: T1.into(),
        remote_updated_at: T1.into(),
    }
}

// --- I1 clause 1 (#59): READY_TO_MERGE requires APPROVED; NULL thread root falls back ---

/// My PR with green CI and a clean merge state, under `decision`.
fn mine_green_clean(decision: Option<&str>) -> Pr {
    Pr {
        review_decision: decision.map(String::from),
        ci_state: Some("SUCCESS".into()),
        merge_state_status: Some("CLEAN".into()),
        ..open_pr("tom")
    }
}

#[test]
fn i1_c1_ready_to_merge_requires_an_approved_decision() {
    let run = |decision: Option<&str>| {
        derive(
            &mine_green_clean(decision),
            &[],
            &[],
            &[],
            &[],
            &[],
            &me(),
            NOW,
        )
    };
    // Control: approved, green and clean is READY_TO_MERGE (any case).
    for approved in ["APPROVED", "approved"] {
        let d = run(Some(approved));
        assert_eq!(d.reason, Reason::ReadyToMerge, "{approved}");
        assert_eq!(d.reasons, [Reason::ReadyToMerge], "{approved}");
    }
    // Green and clean without an APPROVED decision is never READY_TO_MERGE.
    for decision in [None, Some(""), Some("REVIEW_REQUIRED"), Some("COMMENTED")] {
        let d = run(decision);
        assert!(
            !d.reasons.contains(&Reason::ReadyToMerge),
            "{decision:?}: {:?}",
            d.reasons
        );
        assert_eq!(d.reason, Reason::AwaitingReviewers, "{decision:?}");
        assert_eq!(d.my_role, Role::Author, "{decision:?}");
    }
    // CHANGES_REQUESTED (derive compares in any case) is not approval: the
    // PR needs changes and is never also READY_TO_MERGE.
    for changes in [
        "CHANGES_REQUESTED",
        "changes_requested",
        "Changes_Requested",
    ] {
        let d = run(Some(changes));
        assert_eq!(d.reasons, [Reason::ChangesRequested], "{changes}");
        assert!(!d.reasons.contains(&Reason::ReadyToMerge), "{changes}");
    }
}

/// A PR by alice that I reviewed at the head commit, with one thread whose
/// stored root author is NULL and whose comments are given newest first.
fn reviewed_with_rootless_thread(comments: &[(&str, &str)]) -> Vec<Reason> {
    let review = Review {
        author_login: Some("tom".into()),
        state: "COMMENTED".into(),
        commit_sha: Some(HEAD.into()),
        submitted_at: Some(T1.into()),
    };
    let thread = Thread {
        root_author_login: None,
        is_resolved: false,
        comments: comments
            .iter()
            .rev()
            .map(|(a, at)| ThreadComment {
                author_login: Some((*a).into()),
                created_at: (*at).into(),
            })
            .collect(),
    };
    derive(
        &open_pr("alice"),
        &[],
        &[review],
        &[thread],
        &[],
        &[],
        &me(),
        NOW,
    )
    .reasons
}

#[test]
fn i1_c1_null_thread_root_falls_back_to_the_earliest_comment_author() {
    // The earliest comment is mine (any case): my thread, so alice's newer
    // reply needs me.
    assert_eq!(
        reviewed_with_rootless_thread(&[("Tom", T1), ("alice", T2)]),
        [Reason::NewRepliesInMyThreads]
    );
    // The earliest comment is alice's: not my thread, even though I
    // commented and bob replied after me.
    assert_eq!(
        reviewed_with_rootless_thread(&[("alice", T1), ("tom", T2), ("bob", T3)]),
        [Reason::AwaitingAuthor]
    );
}

// --- I2 clause 2 (#59): muted_bots and stale_days from the setting table reach derive ---

/// My open PR created four days before NOW, with green CI.
fn add_old_pr(conn: &Connection, id: &str) {
    conn.execute(
        "INSERT INTO pull_request (node_id, repo_id, number, title, url, author_login, state,
             is_draft, head_sha, ci_state, created_at, remote_updated_at, summary_fetched_at)
         VALUES (?1, 1, CAST(substr(?1, 2) AS INTEGER), ?1, 'https://example.invalid/' || ?1,
             'tom', 'OPEN', 0, ?2, 'SUCCESS', ?3, ?3, ?3)",
        rusqlite::params![id, HEAD, OLD],
    )
    .unwrap();
}

/// One comment event on `pr` at T3 by `actor`.
fn add_event(conn: &Connection, pr: &str, actor: Option<&str>) {
    conn.execute(
        "INSERT INTO pr_event (id, pr_id, kind, actor_login, actor_is_bot, occurred_at)
         VALUES (?1 || ':e', ?1, 'COMMENT', ?2, 1, ?3)",
        rusqlite::params![pr, actor, T3],
    )
    .unwrap();
}

/// S1 no activity; S2 renovate[bot]; S3 dependabot[BOT]; S4 other[bot];
/// S5 an event with no actor; S6 an event by a blank actor login.
fn settings_db() -> Connection {
    let conn = open_in_memory().unwrap();
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'tom');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'web', 'acme/web');",
    )
    .unwrap();
    for id in ["S1", "S2", "S3", "S4", "S5", "S6"] {
        add_old_pr(&conn, id);
    }
    add_event(&conn, "S2", Some("renovate[bot]"));
    add_event(&conn, "S3", Some("dependabot[BOT]"));
    add_event(&conn, "S4", Some("other[bot]"));
    add_event(&conn, "S5", None);
    add_event(&conn, "S6", Some(""));
    conn
}

/// Recomputes S1..S6 in a caller transaction and returns which are stale.
fn stale_ids(conn: &mut Connection) -> Vec<String> {
    let ids: Vec<String> = (1..=6).map(|n| format!("S{n}")).collect();
    let tx = conn.transaction().unwrap();
    assert_eq!(recompute_derived(&tx, &ids, "tom", NOW).unwrap(), 6);
    tx.commit().unwrap();
    conn.prepare("SELECT pr_id FROM pr_derived WHERE is_stale = 1 ORDER BY pr_id")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn i2_c2_load_me_reads_trimmed_mixed_case_muted_bots_and_stale_days() {
    let conn = settings_db();
    conn.execute_batch(
        "INSERT INTO setting (key, value) VALUES
           ('muted_bots', '[\" \\tRenovate[BOT]\\r\\n\", \"\", \" \\t \", null, 42, \"DEPENDABOT[bot]\"]'),
           ('stale_days', '3');",
    )
    .unwrap();
    let viewer = load_me(&conn, " tom ").unwrap();
    assert_eq!(viewer.login, "tom");
    // Trimmed of space/tab/LF/CR; blank, null and non-string entries dropped.
    assert_eq!(viewer.muted_bots, ["Renovate[BOT]", "DEPENDABOT[bot]"]);
    assert_eq!(viewer.stale_days, 3);
}

#[test]
fn i2_c2_settings_table_reaches_derive_through_recompute() {
    let mut conn = settings_db();
    // Control, no settings stored: default stale_days 7 and nobody muted,
    // so nothing four days old is stale.
    assert!(stale_ids(&mut conn).is_empty());
    conn.execute_batch(
        "INSERT INTO setting (key, value) VALUES
           ('muted_bots', '[\" \\tRenovate[BOT]\\r\\n\", \"\", \" \\t \", null, 42, \"DEPENDABOT[bot]\"]'),
           ('stale_days', '3');",
    )
    .unwrap();
    // stale_days 3 reaches derive (S1); the trimmed mixed-case entries mute
    // renovate[bot] and dependabot[BOT] (S2, S3); an unmuted bot (S4), a
    // missing actor (S5) and a blank actor despite blank entries (S6) are
    // activity.
    assert_eq!(stale_ids(&mut conn), ["S1", "S2", "S3"]);
    // stale_days 0 disables the flag.
    conn.execute(
        "UPDATE setting SET value = '0' WHERE key = 'stale_days'",
        [],
    )
    .unwrap();
    assert!(stale_ids(&mut conn).is_empty());
}

// --- I1 clause 3 (#59): closed and ignored-repo PRs stay out of the inbox even when pinned ---

fn add_pinned(conn: &Connection, id: &str, repo: i64, state: &str, disposition: &str) {
    conn.execute(
        "INSERT INTO pull_request (node_id, repo_id, number, title, url, author_login, state,
             is_draft, head_sha, ci_state, created_at, remote_updated_at, summary_fetched_at)
         VALUES (?1, ?2, CAST(substr(?1, 2) AS INTEGER), ?1, 'https://example.invalid/' || ?1,
             'tom', ?3, 0, ?4, 'FAILURE', ?5, ?5, ?5)",
        rusqlite::params![id, repo, state, HEAD, T1],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO pr_local_state (pr_id, disposition, pinned, handled_until)
         VALUES (?1, ?2, 1, ?3)",
        rusqlite::params![id, disposition, T3],
    )
    .unwrap();
}

/// K1 open pinned (control); K2 closed pinned; K3 merged pinned and done;
/// K4 open pinned in an ignored repo; K5 the same, done.
fn pinned_db() -> Connection {
    let mut conn = open_in_memory().unwrap();
    conn.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'tom');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'web', 'acme/web');
         INSERT INTO repo (id, org_id, name, full_name, is_ignored)
             VALUES (3, 1, 'old', 'acme/old', 1);",
    )
    .unwrap();
    add_pinned(&conn, "K1", 1, "OPEN", "INBOX");
    add_pinned(&conn, "K2", 1, "CLOSED", "INBOX");
    add_pinned(&conn, "K3", 1, "MERGED", "DONE");
    add_pinned(&conn, "K4", 3, "OPEN", "INBOX");
    add_pinned(&conn, "K5", 3, "OPEN", "DONE");
    let ids: Vec<String> = (1..=5).map(|n| format!("K{n}")).collect();
    let tx = conn.transaction().unwrap();
    assert_eq!(recompute_derived(&tx, &ids, "tom", NOW).unwrap(), 5);
    tx.commit().unwrap();
    conn
}

const BUCKETS: [InboxBucket; 4] = [
    InboxBucket::NeedsMe,
    InboxBucket::Pinned,
    InboxBucket::Waiting,
    InboxBucket::Done,
];

/// Every (bucket, id) inbox_list returns, with any repo.
fn listed(conn: &mut Connection) -> Vec<(InboxBucket, String)> {
    let mut out = Vec::new();
    for b in BUCKETS {
        for i in inbox_list(conn, "tom", &InboxFilter::bucket(b)).unwrap() {
            out.push((b, i.node_id));
        }
    }
    out
}

/// Only K1: Needs me (red CI) and Pinned.
const ONLY_K1: InboxCounts = InboxCounts {
    needs_me: 1,
    pinned: 1,
    waiting: 0,
    done: 0,
    snoozed: 0,
};

#[test]
fn i1_c3_closed_and_merged_prs_are_excluded_even_when_pinned() {
    let mut conn = pinned_db();
    let got = listed(&mut conn);
    for id in ["K2", "K3"] {
        assert!(!got.iter().any(|(_, i)| i == id), "{id} listed: {got:?}");
    }
    // K2 and K3 would add to Pinned (and K3 to Done) without the state filter.
    let c = inbox_counts(&mut conn, "tom").unwrap();
    assert_eq!(c.pinned, 1, "{c:?}");
    assert_eq!(c.done, 0, "{c:?}");
}

#[test]
fn i1_c3_ignored_repo_prs_are_excluded_even_when_pinned() {
    let mut conn = pinned_db();
    let got = listed(&mut conn);
    for id in ["K4", "K5"] {
        assert!(!got.iter().any(|(_, i)| i == id), "{id} listed: {got:?}");
    }
    let repo3 = InboxFilter {
        bucket: InboxBucket::Pinned,
        repo_id: Some(3),
    };
    assert!(inbox_list(&mut conn, "tom", &repo3).unwrap().is_empty());
    let c = inbox_counts(&mut conn, "tom").unwrap();
    assert_eq!(c.pinned, 1, "{c:?}");
    assert_eq!(c.done, 0, "{c:?}");
}

#[test]
fn i1_c3_only_the_open_pinned_pr_in_a_watched_repo_is_listed_and_counted() {
    let mut conn = pinned_db();
    assert_eq!(
        listed(&mut conn),
        [
            (InboxBucket::NeedsMe, "K1".to_string()),
            (InboxBucket::Pinned, "K1".to_string()),
        ]
    );
    assert_eq!(inbox_counts(&mut conn, "tom").unwrap(), ONLY_K1);
}

// --- I2 extra (#59): muted_bots trims only space, tab, LF and CR, never NBSP ---

/// derive's reasons for alice's PR, which I reviewed at head, where
/// renovate[bot] replied in my thread, with `muted` as the setting.
fn bot_reply_in_my_thread(muted: &[&str]) -> Vec<Reason> {
    let review = Review {
        author_login: Some("tom".into()),
        state: "COMMENTED".into(),
        commit_sha: Some(HEAD.into()),
        submitted_at: Some(T1.into()),
    };
    let thread = Thread {
        root_author_login: Some("tom".into()),
        is_resolved: false,
        comments: [("tom", T1), ("renovate[bot]", T2)]
            .iter()
            .map(|(a, at)| ThreadComment {
                author_login: Some((*a).into()),
                created_at: (*at).into(),
            })
            .collect(),
    };
    let viewer = Me {
        muted_bots: muted.iter().map(|b| b.to_string()).collect(),
        ..me()
    };
    derive(
        &open_pr("alice"),
        &[],
        &[review],
        &[thread],
        &[],
        &[],
        &viewer,
        NOW,
    )
    .reasons
}

#[test]
fn i2_extra_nbsp_is_not_trimmed_from_a_muted_bot_entry() {
    // Control: space, tab, LF and CR are trimmed, so the bot is muted.
    assert_eq!(
        bot_reply_in_my_thread(&[" \t\r\nRenovate[BOT] \n"]),
        [Reason::AwaitingAuthor]
    );
    // NBSP (U+00A0) is kept, as settings.rs and migration 0006 keep it: the
    // entry does not match, so the bot's reply still counts.
    for entry in [
        "\u{a0}renovate[bot]",
        "renovate[bot]\u{a0}",
        "\u{a0}renovate[bot]\u{a0}",
    ] {
        assert_eq!(
            bot_reply_in_my_thread(&[entry]),
            [Reason::NewRepliesInMyThreads],
            "{entry:?}"
        );
    }
}

#[test]
fn i2_extra_nbsp_muted_entry_from_the_setting_table_mutes_nobody() {
    let mut conn = settings_db();
    conn.execute_batch(
        "INSERT INTO setting (key, value) VALUES
           ('muted_bots', '[\"\\u00a0renovate[bot]\", \"dependabot[bot]\\u00a0\"]'),
           ('stale_days', '3');",
    )
    .unwrap();
    let viewer = load_me(&conn, "tom").unwrap();
    assert_eq!(
        viewer.muted_bots,
        ["\u{a0}renovate[bot]", "dependabot[bot]\u{a0}"]
    );
    // Neither bot is muted, so S2 and S3 had activity: only S1 is stale.
    assert_eq!(stale_ids(&mut conn), ["S1"]);
}

// --- I1 extra (#59): archived-repo PRs stay out of the inbox even when pinned ---

#[test]
fn i1_extra_archived_repo_prs_are_excluded_even_when_pinned() {
    let mut conn = pinned_db();
    conn.execute(
        "INSERT INTO repo (id, org_id, name, full_name, is_archived)
         VALUES (4, 1, 'attic', 'acme/attic', 1)",
        [],
    )
    .unwrap();
    add_pinned(&conn, "K6", 4, "OPEN", "INBOX");
    add_pinned(&conn, "K7", 4, "OPEN", "DONE");
    let ids = ["K6".to_string(), "K7".to_string()];
    let tx = conn.transaction().unwrap();
    assert_eq!(recompute_derived(&tx, &ids, "tom", NOW).unwrap(), 2);
    tx.commit().unwrap();
    // Only K1 (open, pinned, watched repo) is listed and counted.
    assert_eq!(
        listed(&mut conn),
        [
            (InboxBucket::NeedsMe, "K1".to_string()),
            (InboxBucket::Pinned, "K1".to_string()),
        ]
    );
    let repo4 = InboxFilter {
        bucket: InboxBucket::Pinned,
        repo_id: Some(4),
    };
    assert!(inbox_list(&mut conn, "tom", &repo4).unwrap().is_empty());
    assert_eq!(inbox_counts(&mut conn, "tom").unwrap(), ONLY_K1);
}
