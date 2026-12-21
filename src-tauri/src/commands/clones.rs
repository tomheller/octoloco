//! W3 (#224): typed commands that scan the stored clone roots and let the
//! user point a repo at a chosen directory. The scan reuses
//! [`crate::git::clone_scan`]; a chosen directory is stored only if its git
//! remote names the repo.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use crate::db::{Db, DbError};
use crate::git::clone_scan;

/// Why a clone command failed; never includes a supplied path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum ClonesError {
    UnknownRepo,
    /// The directory is not a git clone whose remote names the repo.
    RemoteMismatch,
    Database,
}

impl From<&DbError> for ClonesError {
    fn from(error: &DbError) -> Self {
        match error {
            DbError::UnknownRepoId(_) => Self::UnknownRepo,
            _ => Self::Database,
        }
    }
}

/// Outcome of a scan. Counts are `i32` on the wire (specta refuses 64-bit).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ScanSummary {
    /// Repos with at least one clone under the stored roots.
    pub matched: i32,
    /// Repos with none.
    pub unmatched: i32,
    /// Git folders found under the roots.
    pub git_folders: i32,
    /// Of those, how many git could not be asked for their remotes.
    pub unreadable: i32,
    /// The first reason git gave for one of them.
    pub first_error: Option<String>,
    /// Up to three `owner/name`s found on disk that are none of the app's repos
    /// (their org may not be enabled, or its repos not fetched yet).
    pub not_listed: Vec<String>,
    /// Up to three remotes that are not github.com ones, without credentials.
    pub other_remotes: Vec<String>,
    /// Folders in the code root that were not entered (not an enabled org's).
    pub skipped_dirs: Vec<String>,
}

fn count(n: usize) -> Result<i32, ClonesError> {
    i32::try_from(n).map_err(|_| ClonesError::Database)
}

pub fn scan_clones_with(
    db: &Db,
    extra_env: &[(OsString, OsString)],
) -> Result<ScanSummary, ClonesError> {
    // The code root is scanned too, so clones already sitting at
    // `<root>/<org>/<repo>` are recognised without being added as a clone root.
    let code = crate::commands::repos::code_root(db).ok();
    let extra: Vec<std::path::PathBuf> = code.into_iter().collect();
    db.write(|c| {
        // Only the enabled orgs' folders are looked through in the code root.
        let orgs = c
            .prepare("SELECT login FROM org WHERE enabled = 1")?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        let report = clone_scan::scan_clone_roots_with(c, &extra, &orgs, extra_env)?;
        let mut st = c.prepare("SELECT full_name FROM repo")?;
        let names = st
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        let names: BTreeSet<String> = names.iter().map(|n| n.to_ascii_lowercase()).collect();
        let candidates = report.candidates();
        let matched = names.iter().filter(|n| candidates.contains_key(*n)).count();
        let not_listed: Vec<String> = report
            .found
            .keys()
            .filter(|k| !names.contains(*k))
            .take(clone_scan::EXAMPLES)
            .cloned()
            .collect();
        Ok((matched, names.len() - matched, report, not_listed))
    })
    .map_err(|e| ClonesError::from(&e))
    .and_then(|(m, u, r, not_listed)| {
        Ok(ScanSummary {
            matched: count(m)?,
            unmatched: count(u)?,
            git_folders: count(r.clones)?,
            unreadable: count(r.unreadable)?,
            first_error: r.first_error,
            not_listed,
            other_remotes: r.other_remotes,
            skipped_dirs: r.skipped_dirs,
        })
    })
}

pub fn set_repo_local_path_with(
    db: &Db,
    repo_id: i32,
    path: &str,
    extra_env: &[(OsString, OsString)],
) -> Result<(), ClonesError> {
    let full_name: String = db
        .read(|c| {
            use rusqlite::OptionalExtension;
            c.query_row(
                "SELECT full_name FROM repo WHERE id = ?1",
                [i64::from(repo_id)],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(DbError::UnknownRepoId(i64::from(repo_id)))
        })
        .map_err(|e| ClonesError::from(&e))?;
    // A directory that is itself a clone is reported as that clone by a
    // one-root scan; require exactly that, so nested clones never count.
    let dir = Path::new(path)
        .canonicalize()
        .map(crate::platform::plain_path)
        .map_err(|_| ClonesError::RemoteMismatch)?;
    let found = clone_scan::scan_roots(std::slice::from_ref(&dir), extra_env).found;
    let matches = found
        .get(&full_name.to_ascii_lowercase())
        .is_some_and(|paths| paths.contains(&dir));
    let canonical = dir.to_str().map(str::to_string);
    let canonical = canonical
        .filter(|_| matches)
        .ok_or(ClonesError::RemoteMismatch)?;
    db.write(|c| {
        c.execute(
            "UPDATE repo SET local_path = ?2 WHERE id = ?1",
            rusqlite::params![i64::from(repo_id), canonical],
        )?;
        Ok(())
    })
    .map_err(|e| ClonesError::from(&e))
}

/// Scans the clone roots and the code root, off the main thread: it runs
/// `git remote -v` in every clone it finds.
#[tauri::command]
#[specta::specta]
pub async fn scan_clones(db: State<'_, Arc<Db>>) -> Result<ScanSummary, ClonesError> {
    let db = Arc::clone(&db);
    tauri::async_runtime::spawn_blocking(move || scan_clones_with(&db, &[]))
        .await
        .map_err(|_| ClonesError::Database)?
}

#[tauri::command]
#[specta::specta]
pub fn set_repo_local_path(
    db: State<'_, Arc<Db>>,
    repo_id: i32,
    path: String,
) -> Result<(), ClonesError> {
    set_repo_local_path_with(&db, repo_id, &path, &[])
}

#[cfg(test)]
#[path = "clones_tests.rs"]
mod clones_tests;
