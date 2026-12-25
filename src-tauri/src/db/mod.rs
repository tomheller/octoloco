//! SQLite layer: connection setup, migrations, and typed access helpers.
//!
//! One writer connection behind a mutex plus a small read pool. The UI reads
//! from SQLite only; sync writes remote tables and never touches local state.

use std::cmp::Ordering;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use r2d2::Pool;
use r2d2_sqlite::SqliteConnectionManager;
use rusqlite::{Connection, OpenFlags};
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
pub mod review;
pub mod review_session;
#[cfg(test)]
mod review_session_tests;
#[cfg(test)]
mod saved_filter_tests;
pub mod sync_state;
pub mod talk;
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
    /// The file was written by a newer Octoloco than this one. Nothing was
    /// changed; opening it with this version could corrupt it.
    #[error("database schema {found} is newer than this version supports ({supported})")]
    TooNew { found: usize, supported: usize },
    /// The file is missing or older than this build: the app has to open it
    /// first (only it creates and migrates the database).
    #[error("the database is not ready for this version")]
    NotReady,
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
    /// A review-session history field failed its check. Names the field and
    /// the rule only, never the refused value.
    #[error("review session {field} refused: {why}")]
    InvalidReviewSession {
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
    Migrations::new(migration_steps())
}

/// The schema version this build produces: the number of migrations.
pub fn schema_version() -> usize {
    migration_steps().len()
}

fn migration_steps() -> Vec<M<'static>> {
    vec![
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
        M::up(include_str!("../../migrations/0014_review_session.sql")),
        M::up(include_str!("../../migrations/0015_comment_mentions.sql")),
        M::up(include_str!("../../migrations/0016_hide_drafts.sql")),
        M::up(include_str!("../../migrations/0017_repo_activity.sql")),
        M::up(include_str!("../../migrations/0018_talk_events.sql")),
        M::up(include_str!("../../migrations/0019_pr_review.sql")),
        M::up(include_str!("../../migrations/0020_review_draft.sql")),
        M::up(include_str!("../../migrations/0021_replies_and_notes.sql")),
        M::up(include_str!("../../migrations/0022_ci_notes_and_fixes.sql")),
        M::up(include_str!("../../migrations/0023_repo_map.sql")),
        M::up(include_str!("../../migrations/0024_talk_text.sql")),
        M::up(include_str!("../../migrations/0025_talk_seen.sql")),
        M::up(include_str!("../../migrations/0026_staged_comments.sql")),
    ]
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
    ///
    /// A database from an older schema is copied to `<file>.bak-schema-<n>`
    /// first (the newest [`KEEP_BACKUPS`] are kept). A database from a newer
    /// schema is refused with [`DbError::TooNew`] and left untouched.
    pub fn open(path: &Path) -> DbResult<Self> {
        let mut writer = Connection::open(path)?;
        writer.pragma_update(None, "journal_mode", "WAL")?;
        configure(&writer)?;
        guard_and_backup(&writer, path)?;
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

    /// Opens a database for a second process beside the app (U82): never
    /// creates or migrates one.
    pub fn open_ready(path: &Path) -> DbResult<Self> {
        if !path.is_file() {
            return Err(DbError::NotReady);
        }
        let found = {
            let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
            conn.busy_timeout(BUSY_TIMEOUT)?;
            stored_schema(&conn)?
        };
        let supported = schema_version();
        match found.cmp(&supported) {
            Ordering::Less => Err(DbError::NotReady),
            Ordering::Greater => Err(DbError::TooNew { found, supported }),
            Ordering::Equal => Self::open(path),
        }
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

/// What to tell the user when the database cannot be opened at startup.
/// Never includes raw error text; the log has that.
pub fn open_failure_message(e: &DbError, path: &Path) -> String {
    let file = path.display();
    match e {
        DbError::TooNew { .. } => format!(
            "Your Octoloco data was written by a newer version of the app, so this older version will not open it (it could damage the data).\n\nInstall the newer version again, or move this file aside to start fresh:\n{file}"
        ),
        _ => format!(
            "Octoloco could not open its data file:\n{file}\n\nQuit other copies of Octoloco and try again. Backups made before updates sit next to the file (ending in .bak-schema-N)."
        ),
    }
}

/// How many pre-migration backups are kept.
pub const KEEP_BACKUPS: usize = 2;

fn stored_schema(conn: &Connection) -> DbResult<usize> {
    let v: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    Ok(usize::try_from(v).unwrap_or(0))
}

/// Refuses a database newer than this build; copies an older one aside
/// before the migrations run. A backup that cannot be made is logged and does
/// not stop the app from starting.
fn guard_and_backup(conn: &Connection, path: &Path) -> DbResult<()> {
    let found = stored_schema(conn)?;
    let supported = schema_version();
    if found > supported {
        return Err(DbError::TooNew { found, supported });
    }
    if found == 0 || found == supported {
        return Ok(());
    }
    let backup = backup_path(path, found);
    // VACUUM INTO writes a consistent copy even in WAL mode; it refuses to
    // overwrite, so a stale file from an earlier run is cleared first.
    let _ = std::fs::remove_file(&backup);
    let made = backup
        .to_str()
        .ok_or(rusqlite::Error::InvalidPath(backup.clone()))
        .and_then(|b| conn.execute("VACUUM INTO ?1", [b]).map(|_| ()));
    match made {
        Ok(()) => prune_backups(path, KEEP_BACKUPS),
        Err(e) => tracing::warn!(error = %e, "could not back up the database before migrating"),
    }
    Ok(())
}

/// `<db file>.bak-schema-<n>`, next to the database.
pub fn backup_path(db: &Path, schema: usize) -> std::path::PathBuf {
    let mut name = db.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".bak-schema-{schema}"));
    db.with_file_name(name)
}

/// Deletes all but the `keep` backups of `db` with the highest schema number.
pub fn prune_backups(db: &Path, keep: usize) {
    let (Some(dir), Some(name)) = (db.parent(), db.file_name().and_then(|n| n.to_str())) else {
        return;
    };
    let prefix = format!("{name}.bak-schema-");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut found: Vec<(usize, std::path::PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let n = e
                .file_name()
                .to_str()?
                .strip_prefix(&prefix)?
                .parse()
                .ok()?;
            Some((n, e.path()))
        })
        .collect();
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    for (_, p) in found.into_iter().skip(keep) {
        let _ = std::fs::remove_file(p);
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
