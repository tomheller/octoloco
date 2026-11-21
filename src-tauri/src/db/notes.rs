//! D9: private per-PR notes and checklists. Local state only: these
//! tables have no foreign key to `pull_request`, so remote upserts leave
//! them alone, and nothing here has any path to GitHub.

use rusqlite::{Connection, OptionalExtension, params};

use super::detail::{is_node_id, is_timestamp};
use super::{Db, DbError, DbResult};

/// Longest note body, in bytes.
pub const MAX_NOTE_LEN: usize = 20_000;
/// Longest checklist label, in bytes, and most items per PR.
pub const MAX_LABEL_LEN: usize = 500;
pub const MAX_ITEMS: usize = 200;

/// One checklist line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChecklistItem {
    pub label: String,
    pub checked: bool,
}

fn refuse(field: &'static str, why: &'static str) -> DbError {
    DbError::InvalidLocalState { field, why }
}

fn check_pr(pr_id: &str) -> DbResult<()> {
    if is_node_id(pr_id) {
        Ok(())
    } else {
        Err(refuse("pr_id", "not a node id"))
    }
}

/// Stores the note for `pr_id`. An empty body clears it (the row is
/// removed). Inputs are checked before anything is written.
pub fn set_pr_note(conn: &Connection, pr_id: &str, body: &str, at: &str) -> DbResult<()> {
    check_pr(pr_id)?;
    if body.len() > MAX_NOTE_LEN {
        return Err(refuse("note", "too long"));
    }
    if !is_timestamp(at) {
        return Err(refuse("updated_at", "not a timestamp"));
    }
    if body.is_empty() {
        conn.execute("DELETE FROM pr_note WHERE pr_id = ?1", [pr_id])?;
    } else {
        conn.execute(
            "INSERT INTO pr_note (pr_id, body, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(pr_id) DO UPDATE SET
               body = excluded.body, updated_at = excluded.updated_at",
            params![pr_id, body, at],
        )?;
    }
    Ok(())
}

/// The note for `pr_id`, or `None` when there is none.
pub fn get_pr_note(conn: &Connection, pr_id: &str) -> DbResult<Option<String>> {
    check_pr(pr_id)?;
    Ok(conn
        .query_row("SELECT body FROM pr_note WHERE pr_id = ?1", [pr_id], |r| {
            r.get(0)
        })
        .optional()?)
}

/// Replaces the whole checklist for `pr_id` with `items`, in order. An
/// empty slice clears it. All-or-nothing: the delete and inserts share one
/// transaction.
pub fn set_pr_checklist(
    conn: &mut Connection,
    pr_id: &str,
    items: &[ChecklistItem],
) -> DbResult<()> {
    check_pr(pr_id)?;
    if items.len() > MAX_ITEMS {
        return Err(refuse("checklist", "too many items"));
    }
    for it in items {
        if it.label.trim().is_empty() {
            return Err(refuse("label", "empty"));
        }
        if it.label.len() > MAX_LABEL_LEN {
            return Err(refuse("label", "too long"));
        }
    }
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM pr_checklist_item WHERE pr_id = ?1", [pr_id])?;
    for (i, it) in items.iter().enumerate() {
        tx.execute(
            "INSERT INTO pr_checklist_item (pr_id, position, label, checked)
             VALUES (?1, ?2, ?3, ?4)",
            params![pr_id, i as i64, it.label, i64::from(it.checked)],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// The checklist for `pr_id` in stored order (empty when none).
pub fn get_pr_checklist(conn: &Connection, pr_id: &str) -> DbResult<Vec<ChecklistItem>> {
    check_pr(pr_id)?;
    let mut st = conn.prepare(
        "SELECT label, checked FROM pr_checklist_item WHERE pr_id = ?1 ORDER BY position",
    )?;
    let rows = st.query_map([pr_id], |r| {
        Ok(ChecklistItem {
            label: r.get(0)?,
            checked: r.get::<_, i64>(1)? != 0,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

impl Db {
    /// [`set_pr_note`] on the writer connection.
    pub fn set_pr_note(&self, pr_id: &str, body: &str, at: &str) -> DbResult<()> {
        self.write(|c| set_pr_note(c, pr_id, body, at))
    }

    /// [`set_pr_checklist`] on the writer connection.
    pub fn set_pr_checklist(&self, pr_id: &str, items: &[ChecklistItem]) -> DbResult<()> {
        self.write(|c| set_pr_checklist(c, pr_id, items))
    }
}

#[cfg(test)]
#[path = "notes_tests.rs"]
mod notes_tests;
