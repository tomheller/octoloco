//! Due follow-up reminders for Waiting PRs (I14). Reading reminders never
//! changes the PR's inbox bucket, disposition or GitHub state.

use std::collections::HashSet;

use rusqlite::Connection;

use crate::db::{DbError, DbResult, detail::is_timestamp};

use super::query::{InboxBucket, InboxFilter, InboxItem, inbox_list};

/// Returns visible Waiting PRs whose local reminder is due at `now`.
/// Future reminders are excluded. The inbox query remains the source of
/// bucket membership and ordering.
pub fn due_waiting_reminders(
    conn: &mut Connection,
    me: &str,
    now: &str,
) -> DbResult<Vec<InboxItem>> {
    if !is_timestamp(now) {
        return Err(DbError::InvalidLocalState {
            field: "now",
            why: "not a timestamp",
        });
    }
    let due = {
        let mut statement = conn.prepare("SELECT pr_id FROM pr_reminder WHERE due_at <= ?1")?;
        statement
            .query_map([now], |row| row.get::<_, String>(0))?
            .collect::<Result<HashSet<_>, _>>()?
    };
    if due.is_empty() {
        return Ok(Vec::new());
    }
    Ok(
        inbox_list(conn, me, &InboxFilter::bucket(InboxBucket::Waiting))?
            .into_iter()
            .filter(|row| due.contains(&row.node_id))
            .collect(),
    )
}

#[cfg(test)]
#[path = "reminders_tests.rs"]
mod reminders_tests;
