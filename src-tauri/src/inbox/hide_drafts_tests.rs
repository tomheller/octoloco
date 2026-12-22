// S26: with "hide drafts" on, drafts leave the lists unless pinned.
use rusqlite::Connection;

use crate::db::open_in_memory;
use crate::inbox::{InboxBucket, InboxFilter, inbox_counts, inbox_list};

fn db() -> Connection {
    let c = open_in_memory().unwrap();
    c.execute_batch(
        "INSERT INTO account (id, login) VALUES (1, 'me');
         INSERT INTO org (id, account_id, login) VALUES (1, 1, 'acme');
         INSERT INTO repo (id, org_id, name, full_name) VALUES (1, 1, 'r', 'acme/r');",
    )
    .unwrap();
    for (id, draft, bucket, pinned, disposition) in [
        ("ready", 0, "NEEDS_ME", 0, "INBOX"),
        ("draft", 1, "NEEDS_ME", 0, "INBOX"),
        ("waiting", 1, "WAITING", 0, "INBOX"),
        ("done", 1, "WAITING", 0, "DONE"),
        ("pinned", 1, "WAITING", 1, "INBOX"),
    ] {
        c.execute_batch(&format!(
            "INSERT INTO pull_request (node_id, repo_id, number, title, url, state, is_draft,
                 created_at, remote_updated_at, summary_fetched_at)
               VALUES ('{id}', 1, length('{id}') + {pinned} * 10 + {draft} * 100 + unicode('{id}'),
                 't', 'u', 'OPEN', {draft}, 't', 't', 't');
             INSERT INTO pr_derived (pr_id, my_role, bucket, reason, urgency, is_stale, computed_at)
               VALUES ('{id}', 'REVIEWER', '{bucket}', 'DRAFT', 0, 0, 't');
             INSERT INTO pr_local_state (pr_id, pinned, disposition)
               VALUES ('{id}', {pinned}, '{disposition}');"
        ))
        .unwrap();
    }
    c
}

fn ids(c: &mut Connection, bucket: InboxBucket) -> Vec<String> {
    inbox_list(c, "me", &InboxFilter::bucket(bucket))
        .unwrap()
        .into_iter()
        .map(|i| i.node_id)
        .collect()
}

fn hide(c: &Connection, on: bool) {
    let mut s = crate::settings::load(c).unwrap();
    s.hide_drafts = on;
    crate::settings::save(c, &s).unwrap();
}

#[test]
fn s26_hidden_drafts_leave_every_list_and_count_but_pinned_ones_stay() {
    let mut c = db();
    hide(&c, true);
    assert_eq!(ids(&mut c, InboxBucket::NeedsMe), ["ready"]);
    assert_eq!(ids(&mut c, InboxBucket::Waiting), ["pinned"]);
    assert_eq!(ids(&mut c, InboxBucket::Pinned), ["pinned"]);
    assert!(ids(&mut c, InboxBucket::Done).is_empty());
    let n = inbox_counts(&mut c, "me").unwrap();
    assert_eq!((n.needs_me, n.waiting, n.pinned, n.done), (1, 1, 1, 0));
    hide(&c, false);
    let n = inbox_counts(&mut c, "me").unwrap();
    assert_eq!((n.needs_me, n.waiting, n.pinned, n.done), (2, 2, 1, 1));
}
