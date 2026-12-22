//! Settings with defaults and persistence (stored as JSON in the `setting` table).

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::db::DbResult;

/// All user-configurable settings, with defaults applied for missing keys.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub stale_days: u32,
    pub sync_interval_s: u32,
    /// Seconds between closure sweeps (PRs that vanished from discovery).
    pub sweep_interval_s: u32,
    pub worktree_root: String,
    pub muted_bots: Vec<String>,
    /// S25: check names (`*` allowed) that never make a PR's CI red.
    pub ignored_checks: Vec<String>,
    /// S26: keep draft PRs out of the lists and counts (pinned ones stay).
    pub hide_drafts: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            stale_days: 7,
            sync_interval_s: 120,
            sweep_interval_s: 600,
            worktree_root: "~/code".to_string(),
            muted_bots: Vec::new(),
            ignored_checks: Vec::new(),
            hide_drafts: false,
        }
    }
}

fn get_json<T: serde::de::DeserializeOwned>(conn: &Connection, key: &str) -> DbResult<Option<T>> {
    let raw: Option<String> = conn
        .query_row("SELECT value FROM setting WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .optional()?;
    // A value that no longer parses falls back to the default rather than failing the app.
    Ok(raw.and_then(|s| serde_json::from_str(&s).ok()))
}

fn set_json<T: Serialize>(conn: &Connection, key: &str, value: &T) -> DbResult<()> {
    conn.execute(
        "INSERT INTO setting (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        rusqlite::params![key, serde_json::to_string(value)?],
    )?;
    Ok(())
}

/// The characters trimmed from a muted bot entry: exactly space, tab, LF
/// and CR. Migration 0006's v_inbox trims the same four (SQL `trim(x, ...)`),
/// so an entry shown as muted here is muted by the view, and vice versa.
/// `str::trim` would also strip NBSP, U+000B, U+2003 and others that SQL
/// keeps, so it is deliberately not used.
const BOT_TRIM: [char; 4] = [' ', '\t', '\n', '\r'];

/// A muted bot entry as stored and compared: trimmed of `BOT_TRIM`;
/// `None` when nothing is left (a blank entry mutes nobody).
fn clean_bot(s: &str) -> Option<String> {
    let t = s.trim_matches(&BOT_TRIM[..]);
    (!t.is_empty()).then(|| t.to_string())
}

/// Reads muted_bots leniently (D5, #33): a JSON null or other non-string
/// entry is ignored rather than discarding the whole list, and entries are
/// trimmed. A value that is not a JSON array falls back to the default.
fn load_muted_bots(conn: &Connection) -> DbResult<Option<Vec<String>>> {
    let raw: Option<Vec<serde_json::Value>> = get_json(conn, "muted_bots")?;
    Ok(raw.map(|items| {
        items
            .iter()
            .filter_map(|v| v.as_str().and_then(clean_bot))
            .collect()
    }))
}

/// Loads settings, filling defaults for anything not stored.
pub fn load(conn: &Connection) -> DbResult<Settings> {
    let d = Settings::default();
    Ok(Settings {
        stale_days: get_json(conn, "stale_days")?.unwrap_or(d.stale_days),
        sync_interval_s: get_json(conn, "sync_interval_s")?.unwrap_or(d.sync_interval_s),
        sweep_interval_s: get_json(conn, "sweep_interval_s")?.unwrap_or(d.sweep_interval_s),
        worktree_root: get_json(conn, "worktree_root")?.unwrap_or(d.worktree_root),
        muted_bots: load_muted_bots(conn)?.unwrap_or(d.muted_bots),
        ignored_checks: get_json(conn, "ignored_checks")?.unwrap_or(d.ignored_checks),
        hide_drafts: get_json(conn, "hide_drafts")?.unwrap_or(d.hide_drafts),
    })
}

/// Persists every setting.
pub fn save(conn: &Connection, s: &Settings) -> DbResult<()> {
    set_json(conn, "stale_days", &s.stale_days)?;
    set_json(conn, "sync_interval_s", &s.sync_interval_s)?;
    set_json(conn, "sweep_interval_s", &s.sweep_interval_s)?;
    set_json(conn, "worktree_root", &s.worktree_root)?;
    let bots: Vec<String> = s.muted_bots.iter().filter_map(|b| clean_bot(b)).collect();
    set_json(conn, "muted_bots", &bots)?;
    let checks: Vec<&str> = s
        .ignored_checks
        .iter()
        .map(|c| c.trim())
        .filter(|c| !c.is_empty())
        .collect();
    set_json(conn, "ignored_checks", &checks)?;
    set_json(conn, "hide_drafts", &s.hide_drafts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    #[test]
    fn empty_db_yields_defaults() {
        let conn = open_in_memory().unwrap();
        let s = load(&conn).unwrap();
        assert_eq!(s, Settings::default());
        assert_eq!(s.stale_days, 7);
        assert_eq!(s.sync_interval_s, 120);
        assert_eq!(s.worktree_root, "~/code");
        assert!(s.muted_bots.is_empty());
    }

    #[test]
    fn saved_values_persist() {
        let conn = open_in_memory().unwrap();
        let s = Settings {
            stale_days: 14,
            sync_interval_s: 60,
            sweep_interval_s: 1800,
            worktree_root: "/w".into(),
            muted_bots: vec!["ci-bot".into()],
            ignored_checks: vec!["Owners / *".into()],
            hide_drafts: true,
        };
        save(&conn, &s).unwrap();
        save(&conn, &s).unwrap();
        assert_eq!(load(&conn).unwrap(), s);
    }

    #[test]
    fn corrupt_value_falls_back_to_default() {
        let conn = open_in_memory().unwrap();
        conn.execute(
            "INSERT INTO setting (key, value) VALUES ('stale_days', 'oops')",
            [],
        )
        .unwrap();
        assert_eq!(load(&conn).unwrap().stale_days, 7);
    }

    #[test]
    fn saved_muted_bots_drive_v_inbox_json() {
        let conn = open_in_memory().unwrap();
        save(
            &conn,
            &Settings {
                muted_bots: vec!["a".into(), "b".into()],
                ..Settings::default()
            },
        )
        .unwrap();
        let n: i64 = conn
            .query_row(
                "SELECT count(*) FROM json_each((SELECT value FROM setting WHERE key='muted_bots'))",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 2);
    }

    // --- D5 clause 1 (#33): non-string muted_bots entries are ignored by the reader ---

    #[test]
    fn d5_c1_null_and_non_string_entries_are_dropped_not_the_list() {
        let conn = open_in_memory().unwrap();
        conn.execute(
            "INSERT INTO setting (key, value) VALUES ('muted_bots', ?1)",
            [r#"[null, 1, true, {"a": "x"}, ["y"], "ci-bot", "dependabot[bot]"]"#],
        )
        .unwrap();
        assert_eq!(
            load(&conn).unwrap().muted_bots,
            vec!["ci-bot".to_string(), "dependabot[bot]".to_string()]
        );
        // Not an array at all: default (no muted bots), not an error.
        conn.execute(
            "UPDATE setting SET value = '\"ci-bot\"' WHERE key = 'muted_bots'",
            [],
        )
        .unwrap();
        assert!(load(&conn).unwrap().muted_bots.is_empty());
    }

    // --- D5 clause 2 (#33): muted_bots entries are trimmed on read and write ---

    #[test]
    fn d5_c2_entries_are_trimmed_and_blank_ones_dropped() {
        let conn = open_in_memory().unwrap();
        conn.execute(
            "INSERT INTO setting (key, value) VALUES ('muted_bots', ?1)",
            [r#"["  ci-bot ", "\tdependabot[bot]\n", "   "]"#],
        )
        .unwrap();
        assert_eq!(
            load(&conn).unwrap().muted_bots,
            vec!["ci-bot".to_string(), "dependabot[bot]".to_string()]
        );
        save(
            &conn,
            &Settings {
                muted_bots: vec![" renovate[bot] ".into(), "".into(), " ".into()],
                ..Settings::default()
            },
        )
        .unwrap();
        let raw: String = conn
            .query_row(
                "SELECT value FROM setting WHERE key = 'muted_bots'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(raw, r#"["renovate[bot]"]"#);
    }
}
