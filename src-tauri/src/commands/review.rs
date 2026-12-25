//! The review view (U58 to U61): a PR's changes read from the local clone,
//! the files marked viewed and the head last marked reviewed. `git` only
//! fetches; what goes to GitHub is a submitted review (`review_draft`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use base64::Engine as _;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use super::detail::Talk;
use super::review_draft::{self as draft, ReviewDraft, ReviewThread};
use crate::db::detail::plain_path;
use crate::db::review::{self as store, Fetched, Reviewed};
use crate::db::{Db, DbError, talk};
use crate::git::GitError;
use crate::git::find;
use crate::git::moved;
use crate::git::reading;
use crate::git::review::{self as git, FileChange, Image, TextDiff, Tips};

/// Why a review command failed. Codes only: never a path or git's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum ReviewError {
    UnknownPr,
    /// The PR's repo has no local clone.
    NotCloned,
    GitMissing,
    /// The PR could not be fetched and was never fetched before.
    Fetch,
    /// The PR and its base branch share no history in the clone.
    NoBase,
    Git,
    Invalid,
    Database,
}

impl From<DbError> for ReviewError {
    fn from(e: DbError) -> Self {
        match e {
            DbError::InvalidLocalState { .. } => Self::Invalid,
            _ => Self::Database,
        }
    }
}

impl From<GitError> for ReviewError {
    fn from(e: GitError) -> Self {
        match e {
            GitError::GitMissing => Self::GitMissing,
            _ => Self::Git,
        }
    }
}

/// One changed file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ReviewFile {
    pub path: String,
    pub old_path: Option<String>,
    /// added, modified, removed or renamed.
    pub status: String,
    pub additions: u32,
    pub deletions: u32,
    /// The git blob of each side; `None` where the file does not exist.
    pub old_blob: Option<String>,
    pub new_blob: Option<String>,
    pub binary: bool,
    pub image: bool,
    pub submodule: bool,
    /// Marked viewed in exactly this version.
    pub viewed: bool,
    /// What it is for: core, test, docs or generated (U71).
    pub kind: String,
    /// Its place in the suggested reading order.
    pub rank: u32,
}

/// One end of a block that only moved (U72), in lines counted from 1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct MovedSide {
    pub path: String,
    pub line: u32,
}

/// A block the PR only moved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct MovedBlock {
    pub from: MovedSide,
    pub to: MovedSide,
    pub count: u32,
    /// The lines are equal but for the space around them.
    pub reindented: bool,
    /// It stayed where it was and was only indented anew.
    pub in_place: bool,
}

/// A line that has the text searched for (U74).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct FindHit {
    pub path: String,
    pub line: u32,
    pub text: String,
    /// The line looks like where the name is defined.
    pub defines: bool,
}

/// What a search over the whole repo at the PR's head found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct FindResult {
    pub hits: Vec<FindHit>,
    /// Files whose path has the text.
    pub files: Vec<String>,
    /// There is more than what is here.
    pub more: bool,
}

/// A whole file at the PR's head.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub enum RepoFile {
    Text(String),
    Binary,
    TooLarge,
}

/// A head that was reviewed, and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ReviewMark {
    pub head: String,
    pub at: String,
}

/// What changed since the last review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct SinceReview {
    pub at: String,
    /// True for a review submitted on GitHub, false for a mark made here.
    pub on_github: bool,
    /// `None` when the reviewed version can no longer be had.
    pub files: Option<Vec<ReviewFile>>,
    /// False when changes from the base branch may be mixed in.
    pub exact: bool,
}

/// A PR's changes, ready to review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ReviewData {
    pub head: String,
    pub files: Vec<ReviewFile>,
    pub since: Option<SinceReview>,
    /// The mark made in the app, to restore it on undo.
    pub mark: Option<ReviewMark>,
    /// GitHub could not be reached: this is what was fetched before.
    pub offline: bool,
    /// The base branch already has every commit of the PR, and no merge
    /// commit says from where.
    pub merged: bool,
    /// I opened this PR, so GitHub takes only comments from me.
    pub own: bool,
    /// My comments that are not submitted yet, and the summary so far.
    pub drafts: Vec<ReviewDraft>,
    pub summary: String,
    /// The review threads on GitHub, as last synced.
    pub threads: Vec<ReviewThread>,
    /// GitHub has older threads than these.
    pub more_threads: bool,
    /// The PR's description, as Markdown; `None` until it was read.
    pub body: Option<String>,
    pub talk: Talk,
}

/// One changed stretch, in lines counted from 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
pub struct DiffChange {
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
}

/// Both versions of a file and where they differ.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub enum FileDiff {
    Text {
        old: String,
        new: String,
        changes: Vec<DiffChange>,
    },
    Binary,
    TooLarge,
}

/// One version of an image.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub enum ReviewImage {
    /// A `data:` URL and the file's size in bytes.
    Data {
        url: String,
        bytes: u32,
    },
    TooLarge,
    /// In Git LFS and not downloaded.
    Lfs,
}

pub(super) struct Pr {
    pub(super) number: i64,
    base: Option<String>,
    head: Option<String>,
    pub(super) clone: PathBuf,
}

pub(super) fn load(db: &Db, pr_id: &str) -> Result<Pr, ReviewError> {
    let row = db.read(|c| {
        Ok(c.query_row(
            "SELECT p.number, p.base_ref, p.head_sha, r.local_path
               FROM pull_request p JOIN repo r ON r.id = p.repo_id WHERE p.node_id = ?1",
            [pr_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            },
        )
        .optional()?)
    })?;
    let (number, base, head, clone) = row.ok_or(ReviewError::UnknownPr)?;
    let clone = clone
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .ok_or(ReviewError::NotCloned)?;
    Ok(Pr {
        number,
        base,
        head,
        clone,
    })
}

/// The image type a file name stands for, among those a webview can draw.
fn image_type(path: &str) -> Option<&'static str> {
    let ext = path.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" | "apng" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        _ => return None,
    })
}

fn files(changes: Vec<FileChange>, viewed: &HashMap<String, String>) -> Vec<ReviewFile> {
    let ranks = reading::ranks(&changes);
    changes
        .into_iter()
        .zip(ranks)
        .map(|(f, rank)| ReviewFile {
            kind: reading::kind(&f.path).as_str().into(),
            rank,
            // A removed file is viewed as the version that was removed.
            viewed: f
                .new_blob
                .as_ref()
                .or(f.old_blob.as_ref())
                .is_some_and(|b| viewed.get(&f.path) == Some(b)),
            image: !f.submodule && image_type(&f.path).is_some(),
            path: f.path,
            old_path: f.old_path,
            status: f.status.into(),
            additions: f.additions,
            deletions: f.deletions,
            old_blob: f.old_blob,
            new_blob: f.new_blob,
            binary: f.binary,
            submodule: f.submodule,
        })
        .collect()
}

/// The PR's head and base: as fetched before when that is still current, else
/// fetched now; the earlier ones when GitHub cannot be reached.
fn tips(db: &Db, pr_id: &str, pr: &Pr) -> Result<(Tips, bool), ReviewError> {
    let base = pr.base.as_deref().ok_or(ReviewError::NoBase)?;
    let before = db.read(|c| store::fetched(c, pr_id))?;
    let local = git::local_tips(&pr.clone, pr.number)
        // Tips fetched for another base branch would show the wrong changes.
        .filter(|t| {
            before
                .as_ref()
                .is_some_and(|f| f.base == base && f.head == t.head)
        });
    if let Some(t) = &local
        && pr
            .head
            .as_deref()
            .is_some_and(|h| h.eq_ignore_ascii_case(&t.head))
    {
        return Ok((t.clone(), false));
    }
    match git::fetch_tips(&pr.clone, pr.number, base) {
        Ok(t) => {
            let f = Fetched {
                head: t.head.clone(),
                base: base.to_string(),
            };
            db.write(|c| store::set_fetched(c, pr_id, &f))?;
            Ok((t, false))
        }
        Err(GitError::GitMissing) => Err(ReviewError::GitMissing),
        Err(_) => local.map(|t| (t, true)).ok_or(ReviewError::Fetch),
    }
}

/// The PR's changes at `tips`: the commit it is compared with, the base
/// branch as it was before a merge, and the changed files.
pub(super) fn changes(
    clone: &std::path::Path,
    tips: &Tips,
) -> Result<(String, String, Vec<FileChange>), ReviewError> {
    let mut base = tips.base.clone();
    let mut from = git::merge_base(clone, &base, &tips.head).map_err(|_| ReviewError::NoBase)?;
    if from == tips.head
        && let Some(before) = git::base_before_merge(clone, &base, &tips.head)
    {
        from = git::merge_base(clone, &before, &tips.head)?;
        base = before;
    }
    let files = git::changed_files(clone, &from, &tips.head)?;
    Ok((from, base, files))
}

/// A PR's changes for a reader other than the user (U82): nothing here
/// counts as the user having looked at it.
pub(crate) struct Changed {
    pub clone: PathBuf,
    pub head: String,
    pub offline: bool,
    pub files: Vec<ReviewFile>,
}

pub(crate) fn changed(db: &Db, pr_id: &str) -> Result<Changed, ReviewError> {
    let pr = load(db, pr_id)?;
    let (tips, offline) = tips(db, pr_id, &pr)?;
    let (_, _, changed) = changes(&pr.clone, &tips)?;
    let mut files = files(changed, &HashMap::new());
    files.sort_by_key(|f| f.rank);
    Ok(Changed {
        clone: pr.clone,
        head: tips.head,
        offline,
        files,
    })
}

pub fn open_review_with(db: &Db, pr_id: &str) -> Result<ReviewData, ReviewError> {
    let pr = load(db, pr_id)?;
    let (tips, offline) = tips(db, pr_id, &pr)?;
    let (from, base, changed) = changes(&pr.clone, &tips)?;
    let (own, waiting, summary, threads) = draft::load(db, pr_id, &pr.clone, &changed)?;
    let (viewed, mark, github, said) = db.read(|c| {
        Ok((
            store::viewed_files(c, pr_id)?.into_iter().collect(),
            store::reviewed(c, pr_id)?,
            store::my_github_review(c, pr_id)?,
            talk::load(c, pr_id)?,
        ))
    })?;
    // The newer of my mark here and my review on GitHub.
    let last = match (&mark, github) {
        (Some(m), Some(g)) if g.at > m.at => Some((g, true)),
        (Some(m), _) => Some((m.clone(), false)),
        (None, g) => g.map(|g| (g, true)),
    };
    let since = last.map(|(r, on_github)| {
        let changed = git::have_commit(&pr.clone, &r.head)
            .then(|| git::changed_since(&pr.clone, &base, &r.head, &tips.head).ok())
            .flatten();
        SinceReview {
            at: r.at,
            on_github,
            exact: changed.as_ref().is_some_and(|c| c.1),
            files: changed.map(|c| files(c.0, &viewed)),
        }
    });
    db.write(|c| talk::first_look(c, pr_id, &crate::db::writers::now_iso()))?;
    Ok(ReviewData {
        files: files(changed, &viewed),
        own,
        drafts: waiting,
        summary,
        more_threads: said
            .threads_total
            .is_some_and(|n| n as usize > threads.len()),
        body: said.body.clone(),
        talk: Talk::from(said),
        threads,
        merged: from == tips.head,
        head: tips.head,
        since,
        mark: mark.map(|m| ReviewMark {
            head: m.head,
            at: m.at,
        }),
        offline,
    })
}

pub fn review_file_with(
    db: &Db,
    pr_id: &str,
    old_blob: Option<&str>,
    new_blob: Option<&str>,
    ignore_whitespace: bool,
) -> Result<FileDiff, ReviewError> {
    let pr = load(db, pr_id)?;
    Ok(
        match git::text_diff(&pr.clone, old_blob, new_blob, ignore_whitespace)? {
            TextDiff::Text { old, new, changes } => FileDiff::Text {
                old,
                new,
                changes: changes
                    .into_iter()
                    .map(|c| DiffChange {
                        old_start: c.old_start,
                        old_count: c.old_count,
                        new_start: c.new_start,
                        new_count: c.new_count,
                    })
                    .collect(),
            },
            TextDiff::Binary => FileDiff::Binary,
            TextDiff::TooLarge => FileDiff::TooLarge,
        },
    )
}

/// Searches the whole repo at the PR's head, as fetched last.
pub fn find_in_repo_with(
    db: &Db,
    pr_id: &str,
    text: &str,
    word: bool,
) -> Result<FindResult, ReviewError> {
    let text = text.trim();
    // One letter is in every line; more than a line is in none.
    if text.chars().count() < 2 || text.len() > 200 || text.contains(char::is_control) {
        return Err(ReviewError::Invalid);
    }
    let pr = load(db, pr_id)?;
    let tips = git::local_tips(&pr.clone, pr.number).ok_or(ReviewError::Fetch)?;
    let f = find::find(&pr.clone, &tips.head, text, word)?;
    Ok(FindResult {
        hits: f
            .hits
            .into_iter()
            .map(|h| FindHit {
                path: h.path,
                line: h.line,
                text: h.text,
                defines: h.defines,
            })
            .collect(),
        files: f.files,
        more: f.more,
    })
}

/// Any file at the PR's head, as fetched last.
pub fn repo_file_with(db: &Db, pr_id: &str, path: &str) -> Result<RepoFile, ReviewError> {
    if !plain_path(path) {
        return Err(ReviewError::Invalid);
    }
    let pr = load(db, pr_id)?;
    let tips = git::local_tips(&pr.clone, pr.number).ok_or(ReviewError::Fetch)?;
    let blob = find::blob_at(&pr.clone, &tips.head, path)?.ok_or(ReviewError::Invalid)?;
    Ok(match git::text_diff(&pr.clone, None, Some(&blob), false)? {
        TextDiff::Text { new, .. } => RepoFile::Text(new),
        TextDiff::Binary => RepoFile::Binary,
        TextDiff::TooLarge => RepoFile::TooLarge,
    })
}

/// The blocks the PR only moved, in the version fetched last.
pub fn moved_code_with(db: &Db, pr_id: &str) -> Result<Vec<MovedBlock>, ReviewError> {
    let pr = load(db, pr_id)?;
    let tips = git::local_tips(&pr.clone, pr.number).ok_or(ReviewError::Fetch)?;
    let (from, _, files) = changes(&pr.clone, &tips)?;
    let blocks = moved::moved(&pr.clone, &from, &tips.head, &files)?;
    Ok(blocks
        .into_iter()
        .map(|m| MovedBlock {
            from: MovedSide {
                path: files[m.from_file].path.clone(),
                line: m.from_line,
            },
            to: MovedSide {
                path: files[m.to_file].path.clone(),
                line: m.to_line,
            },
            count: m.count,
            reindented: m.reindented,
            in_place: m.in_place,
        })
        .collect())
}

pub fn review_image_with(
    db: &Db,
    pr_id: &str,
    path: &str,
    blob: &str,
) -> Result<ReviewImage, ReviewError> {
    let kind = image_type(path).ok_or(ReviewError::Invalid)?;
    let pr = load(db, pr_id)?;
    Ok(match git::image(&pr.clone, blob)? {
        Image::Bytes(b) => ReviewImage::Data {
            bytes: u32::try_from(b.len()).unwrap_or(u32::MAX),
            url: format!(
                "data:{kind};base64,{}",
                base64::engine::general_purpose::STANDARD.encode(b)
            ),
        },
        Image::TooLarge => ReviewImage::TooLarge,
        Image::Lfs => ReviewImage::Lfs,
    })
}

pub fn set_reviewed_with(
    db: &Db,
    pr_id: &str,
    mark: Option<ReviewMark>,
) -> Result<(), ReviewError> {
    let pr = load(db, pr_id)?;
    let mark = mark.map(|m| Reviewed {
        head: m.head,
        at: m.at,
    });
    db.write(|c| store::set_reviewed(c, pr_id, mark.as_ref()))?;
    if let Some(m) = &mark {
        git::keep_reviewed(&pr.clone, pr.number, &m.head)?;
    }
    Ok(())
}

pub(super) async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, ReviewError> + Send + 'static,
) -> Result<T, ReviewError> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|_| ReviewError::Git)?
}

/// Fetches PR `pr_id` into the local clone when it moved, and lists its
/// changed files, in all and since my last review.
#[tauri::command]
#[specta::specta]
pub async fn open_review(db: State<'_, Arc<Db>>, pr_id: String) -> Result<ReviewData, ReviewError> {
    let db = Arc::clone(&db);
    blocking(move || open_review_with(&db, &pr_id)).await
}

/// Both versions of one file, by the blobs `open_review` named.
#[tauri::command]
#[specta::specta]
pub async fn review_file(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    old_blob: Option<String>,
    new_blob: Option<String>,
    ignore_whitespace: bool,
) -> Result<FileDiff, ReviewError> {
    let db = Arc::clone(&db);
    blocking(move || {
        review_file_with(
            &db,
            &pr_id,
            old_blob.as_deref(),
            new_blob.as_deref(),
            ignore_whitespace,
        )
    })
    .await
}

/// Finds text in the whole repo at the PR's head (U74).
#[tauri::command]
#[specta::specta]
pub async fn find_in_repo(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    text: String,
    word: bool,
) -> Result<FindResult, ReviewError> {
    let db = Arc::clone(&db);
    blocking(move || find_in_repo_with(&db, &pr_id, &text, word)).await
}

/// Any file of the repo at the PR's head (U74).
#[tauri::command]
#[specta::specta]
pub async fn repo_file(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    path: String,
) -> Result<RepoFile, ReviewError> {
    let db = Arc::clone(&db);
    blocking(move || repo_file_with(&db, &pr_id, &path)).await
}

/// The blocks the PR only moved (U72).
#[tauri::command]
#[specta::specta]
pub async fn moved_code(
    db: State<'_, Arc<Db>>,
    pr_id: String,
) -> Result<Vec<MovedBlock>, ReviewError> {
    let db = Arc::clone(&db);
    blocking(move || moved_code_with(&db, &pr_id)).await
}

/// One version of an image as a `data:` URL.
#[tauri::command]
#[specta::specta]
pub async fn review_image(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    path: String,
    blob: String,
) -> Result<ReviewImage, ReviewError> {
    let db = Arc::clone(&db);
    blocking(move || review_image_with(&db, &pr_id, &path, &blob)).await
}

/// Marks a file viewed in version `blob`, or not viewed without one.
#[tauri::command]
#[specta::specta]
pub fn set_file_viewed(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    path: String,
    blob: Option<String>,
) -> Result<(), ReviewError> {
    let now = crate::db::writers::now_iso();
    Ok(db.write(|c| store::set_file_viewed(c, &pr_id, &path, blob.as_deref(), &now))?)
}

/// Records the head just reviewed (local only), or restores an earlier mark.
#[tauri::command]
#[specta::specta]
pub async fn set_reviewed(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    mark: Option<ReviewMark>,
) -> Result<(), ReviewError> {
    let db = Arc::clone(&db);
    blocking(move || set_reviewed_with(&db, &pr_id, mark)).await
}

#[cfg(test)]
#[path = "review_tests.rs"]
mod review_tests;
