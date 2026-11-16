//! Settings with defaults and persistence (stored as JSON in the `setting` table).

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::db::DbResult;

/// All user-configurable settings, with defaults applied for missing keys.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub stale_days: u32,
    pub sync_interval_s: u32,
    pub worktree_root: String,
    pub worktree_layout: String,
    pub muted_bots: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            stale_days: 7,
            sync_interval_s: 120,
            worktree_root: "~/worktrees".to_string(),
            worktree_layout: "{root}/{repo}/pr-{number}".to_string(),
            muted_bots: Vec::new(),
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

/// Loads settings, filling defaults for anything not stored.
pub fn load(conn: &Connection) -> DbResult<Settings> {
    let d = Settings::default();
    Ok(Settings {
        stale_days: get_json(conn, "stale_days")?.unwrap_or(d.stale_days),
        sync_interval_s: get_json(conn, "sync_interval_s")?.unwrap_or(d.sync_interval_s),
        worktree_root: get_json(conn, "worktree_root")?.unwrap_or(d.worktree_root),
        worktree_layout: get_json(conn, "worktree_layout")?.unwrap_or(d.worktree_layout),
        muted_bots: get_json(conn, "muted_bots")?.unwrap_or(d.muted_bots),
    })
}

/// Persists every setting.
pub fn save(conn: &Connection, s: &Settings) -> DbResult<()> {
    set_json(conn, "stale_days", &s.stale_days)?;
    set_json(conn, "sync_interval_s", &s.sync_interval_s)?;
    set_json(conn, "worktree_root", &s.worktree_root)?;
    set_json(conn, "worktree_layout", &s.worktree_layout)?;
    set_json(conn, "muted_bots", &s.muted_bots)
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
        assert_eq!(s.worktree_root, "~/worktrees");
        assert!(s.muted_bots.is_empty());
    }

    #[test]
    fn saved_values_persist() {
        let conn = open_in_memory().unwrap();
        let s = Settings {
            stale_days: 14,
            sync_interval_s: 60,
            worktree_root: "/w".into(),
            worktree_layout: "{root}/{repo}-{number}".into(),
            muted_bots: vec!["ci-bot".into()],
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
}
