//! SQLite layer: connection setup, migrations, and typed access helpers.
//!
//! One writer connection behind a mutex plus a small read pool. The UI reads
//! from SQLite only; sync writes remote tables and never touches local state.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use r2d2::Pool;
use r2d2_sqlite::SqliteConnectionManager;
use rusqlite::Connection;
use rusqlite_migration::{M, Migrations};

pub mod accounts;
#[cfg(test)]
mod connection_tests;
pub mod detail;
pub mod discovery;
pub mod disposition;
pub mod gh_status;
#[cfg(test)]
mod inbox_view_tests;
#[cfg(test)]
mod local_state_tests;
#[cfg(test)]
mod migrations_tests;
#[cfg(test)]
mod multi_account_tests;
pub mod notes;
pub mod orgs;
#[cfg(test)]
mod perf_tests;
pub mod pr_files;
#[cfg(test)]
mod queries_tests;
pub mod reminders;
pub mod repo_ignore;
#[cfg(test)]
mod repo_ignore_tests;
pub mod repo_mute;
#[cfg(test)]
mod repo_mute_tests;
#[cfg(test)]
mod saved_filter_tests;
pub mod sync_state;
pub mod viewed;
pub mod workspace_crud;
#[cfg(test)]
mod workspace_crud_tests;
#[cfg(test)]
mod write_panic_tests;
pub mod writers;

/// Typed errors for the database layer.
#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("migration error: {0}")]
    Migration(#[from] rusqlite_migration::Error),
    #[error("pool error: {0}")]
    Pool(#[from] r2d2::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("no me login given; the inbox cannot be computed")]
    MissingMe,
    #[error("writer lock poisoned")]
    Poisoned,
    /// A write closure panicked; its transaction was rolled back. Carries
    /// no panic text on purpose.
    #[error("write aborted: the write closure panicked and was rolled back")]
    WriteAborted,
    #[error("pull request {pr} names repo {repo}, which is neither in the batch nor stored")]
    UnknownRepo { pr: String, repo: String },
    #[error("invalid participant {login:?}: {why}")]
    InvalidParticipant { login: String, why: &'static str },
    #[error("sync_state error {0:?} is not a short error code")]
    InvalidSyncErrorCode(String),
    /// A `sync_state` field failed its allow-list or length cap. Names the
    /// field and the rule only, never the refused value.
    #[error("sync_state {field} refused: {why}")]
    InvalidSyncState {
        field: &'static str,
        why: &'static str,
    },
    #[error("{0:?} is not a GitHub login")]
    InvalidOrgLogin(String),
    #[error("no repo with id {0} is stored")]
    UnknownRepoId(i64),
    #[error("no org {0:?} is stored")]
    UnknownOrg(String),
    #[error("more than one stored org matches {0:?}")]
    AmbiguousOrg(String),
    #[error("detail for pull request {pr}: invalid {field}: {why}")]
    InvalidDetail {
        pr: String,
        field: &'static str,
        why: &'static str,
    },
    /// A viewed-state field failed its check. Names the field and the rule
    /// only, never the refused value.
    #[error("viewed state {field} refused: {why}")]
    InvalidViewed {
        field: &'static str,
        why: &'static str,
    },
    /// A changed-files field failed its check. Names the field and the rule
    /// only, never the refused value.
    #[error("pr file {field} refused: {why}")]
    InvalidPrFile {
        field: &'static str,
        why: &'static str,
    },
    /// A local-state field failed its check. Names the field and the rule
    /// only, never the refused value.
    #[error("local state {field} refused: {why}")]
    InvalidLocalState {
        field: &'static str,
        why: &'static str,
    },
    /// A workspace field failed its check. Names the field and the rule
    /// only, never the refused value.
    #[error("workspace {field} refused: {why}")]
    InvalidWorkspace {
        field: &'static str,
        why: &'static str,
    },
    #[error("no workspace with id {0} is stored")]
    UnknownWorkspace(i64),
    #[error("detail names pull request {0}, which is not stored")]
    UnknownPr(String),
    /// A gh status field failed its check. Names the field and the rule
    /// only, never the refused value.
    #[error("gh status {field} refused: {why}")]
    InvalidGhStatus {
        field: &'static str,
        why: &'static str,
    },
}

pub type DbResult<T> = Result<T, DbError>;

const BUSY_TIMEOUT: Duration = Duration::from_millis(5000);

/// File name of the database inside the app data directory (D4).
pub const DB_FILE_NAME: &str = "octoloco.db";

/// Size of the read pool beside the single writer (K2).
pub const READ_POOL_SIZE: u32 = 4;

/// All migrations in order. Pragmas live in connection setup, not in migrations.
pub fn migrations() -> Migrations<'static> {
    Migrations::new(vec![
        M::up(include_str!("../../migrations/0001_init.sql")),
        M::up(include_str!("../../migrations/0002_inbox_requires_me.sql")),
        M::up(include_str!("../../migrations/0003_participant_kind.sql")),
        M::up(include_str!(
            "../../migrations/0004_participant_login_nocase.sql"
        )),
        M::up(include_str!("../../migrations/0005_inbox_me_nocase.sql")),
        M::up(include_str!(
            "../../migrations/0006_inbox_muted_bots_edges.sql"
        )),
        M::up(include_str!("../../migrations/0007_gh_status.sql")),
        M::up(include_str!("../../migrations/0008_pr_notes_checklist.sql")),
        M::up(include_str!("../../migrations/0009_pr_reminder.sql")),
        M::up(include_str!("../../migrations/0010_pr_file.sql")),
        M::up(include_str!(
            "../../migrations/0011_saved_filter_repo_mute.sql"
        )),
        M::up(include_str!("../../migrations/0012_multi_account.sql")),
        M::up(include_str!("../../migrations/0013_my_team_account.sql")),
    ])
}

/// Applies pragmas that must be set on every connection.
pub fn configure(conn: &Connection) -> DbResult<()> {
    conn.busy_timeout(BUSY_TIMEOUT)?;
    conn.pragma_update(None, "foreign_keys", true)?;
    Ok(())
}

/// Brings a connection to the latest schema. Safe to call repeatedly.
pub fn migrate(conn: &mut Connection) -> DbResult<()> {
    migrations().to_latest(conn)?;
    Ok(())
}

/// Writer connection plus a read pool over the same file.
pub struct Db {
    writer: Mutex<Connection>,
    readers: Pool<SqliteConnectionManager>,
}

impl Db {
    /// Opens (creating if needed) the DB at `path`, enables WAL, and migrates.
    pub fn open(path: &Path) -> DbResult<Self> {
        let mut writer = Connection::open(path)?;
        writer.pragma_update(None, "journal_mode", "WAL")?;
        configure(&writer)?;
        migrate(&mut writer)?;
        let manager = SqliteConnectionManager::file(path).with_init(|c| {
            c.busy_timeout(BUSY_TIMEOUT)?;
            c.pragma_update(None, "foreign_keys", true)?;
            c.pragma_update(None, "query_only", true) // readers can never write
        });
        let readers = Pool::builder().max_size(READ_POOL_SIZE).build(manager)?;
        Ok(Self {
            writer: Mutex::new(writer),
            readers,
        })
    }

    /// Opens the DB as [`DB_FILE_NAME`] inside `app_data_dir` (D4), which
    /// the caller has created.
    pub fn open_in_dir(app_data_dir: &Path) -> DbResult<Self> {
        Self::open(&app_data_dir.join(DB_FILE_NAME))
    }

    /// Runs `f` on the single writer connection.
    ///
    /// A panic inside `f` never poisons the writer: it is caught here, any
    /// transaction `f` left open is rolled back, and the call returns
    /// [`DbError::WriteAborted`]. The panic payload is dropped unread, so its
    /// text reaches no error value or table. Should the lock ever be poisoned
    /// anyway, it is recovered the same way instead of failing every later
    /// write.
    pub fn write<T>(&self, f: impl FnOnce(&mut Connection) -> DbResult<T>) -> DbResult<T> {
        let mut guard = self.writer.lock().unwrap_or_else(|poisoned| {
            self.writer.clear_poison();
            let conn = PoisonError::into_inner(poisoned);
            rollback_open_transaction(&conn);
            conn
        });
        match catch_unwind(AssertUnwindSafe(|| f(&mut guard))) {
            Ok(result) => result,
            Err(payload) => {
                drop(payload);
                rollback_open_transaction(&guard);
                Err(DbError::WriteAborted)
            }
        }
    }

    /// Runs `f` on a pooled read connection.
    pub fn read<T>(&self, f: impl FnOnce(&Connection) -> DbResult<T>) -> DbResult<T> {
        let conn = self.readers.get()?;
        f(&conn)
    }
}

/// Rolls back a transaction left open on `conn` (e.g. by a panicking write
/// closure that began one with plain SQL). A no-op in autocommit mode.
fn rollback_open_transaction(conn: &Connection) {
    if !conn.is_autocommit() {
        // Errors are ignored: if SQLite already ended the transaction there
        // is nothing to undo.
        let _ = conn.execute_batch("ROLLBACK");
    }
}

/// Opens a migrated in-memory DB (for tests and tooling).
pub fn open_in_memory() -> DbResult<Connection> {
    let mut conn = Connection::open_in_memory()?;
    configure(&conn)?;
    migrate(&mut conn)?;
    Ok(conn)
}

/// Sets the viewing user that `v_inbox` compares event actors against.
fn set_me(conn: &Connection, login: &str) -> DbResult<()> {
    conn.execute(
        "INSERT INTO me (id, login) VALUES (1, ?1)
         ON CONFLICT(id) DO UPDATE SET login = excluded.login",
        [login],
    )?;
    Ok(())
}

/// Node ids visible in the inbox for `me`. Sets `me` and reads in one
/// transaction on the given (writer) connection, so callers with different
/// `me` values cannot interleave. Refuses an empty `me`.
pub fn inbox_ids_on_writer(conn: &mut Connection, me: &str) -> DbResult<Vec<String>> {
    if me.trim().is_empty() {
        return Err(DbError::MissingMe);
    }
    let tx = conn.transaction()?;
    set_me(&tx, me)?;
    let ids = {
        let mut stmt = tx.prepare("SELECT node_id FROM v_inbox ORDER BY node_id")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    tx.commit()?;
    Ok(ids)
}

impl Db {
    /// Inbox ids for `me`; the `me` row is only ever written on the writer connection.
    pub fn inbox_ids(&self, me: &str) -> DbResult<Vec<String>> {
        self.write(|c| inbox_ids_on_writer(c, me))
    }
}
