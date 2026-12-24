//! U75: working through the feedback on a PR. Comments in full, a suggested
//! change put into the PR's worktree, a file opened in the editor at a line,
//! and threads ticked off. Nothing here writes to GitHub, commits or pushes;
//! the user does that.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use super::review::{self, ReviewError};
use super::review_draft::{ThreadNote, client_for_pr, read_area};
use super::routing::{ClientSource, SystemClients};
use super::settings::get_settings_with;
use super::worktree::{Spawner, SystemSpawner, existing};
use crate::db::detail::plain_path;
use crate::db::{Db, review as store};
use crate::gh::threads::{self, Placed};
use crate::git::review::have_commit;
use crate::git::{find, review as git, suggestion};

/// Why a fix step did not happen. Codes only; nothing changed on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum FixError {
    /// The PR has no worktree yet.
    NoWorktree,
    /// GitHub could not be read.
    Offline,
    /// The comment has no single suggestion for lines of the new version.
    NoSuggestion,
    /// The lines are not in the worktree as the suggestion knew them.
    Changed,
    /// The file is not in the worktree, or is no plain text file there.
    NoFile,
    /// The file could not be written.
    Write,
    /// No editor command is saved, or it could not be started.
    Editor,
    Local,
}

/// Where a suggestion went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct Applied {
    pub path: String,
    pub line: u32,
}

/// A thread's comments in full.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ThreadNotes {
    pub id: String,
    pub notes: Vec<ThreadNote>,
}

/// The PR's worktree. Never the clone itself (W1): a linked worktree has a
/// `.git` file, a clone a folder.
fn worktree(db: &Db, pr_id: &str) -> Result<PathBuf, FixError> {
    let w = existing(db, pr_id).map_err(|_| FixError::Local)?;
    let path = PathBuf::from(w.ok_or(FixError::NoWorktree)?.path);
    if path.join(".git").is_file() {
        Ok(path)
    } else {
        Err(FixError::NoWorktree)
    }
}

/// `path` inside `root`, when it is a plain file there and no link on the way
/// leads elsewhere.
fn file_in(root: &Path, path: &str) -> Result<PathBuf, FixError> {
    let rel = Path::new(path);
    if !plain_path(path) || !rel.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(FixError::NoFile);
    }
    let mut at = root.to_path_buf();
    for part in rel.components() {
        at.push(part);
        let meta = std::fs::symlink_metadata(&at).map_err(|_| FixError::NoFile)?;
        if meta.file_type().is_symlink() {
            return Err(FixError::NoFile);
        }
    }
    if at.is_file() {
        Ok(at)
    } else {
        Err(FixError::NoFile)
    }
}

/// The threads of the PR with every comment in full.
pub async fn full_threads_with<S: ClientSource>(
    src: &S,
    db: &Arc<Db>,
    pr_id: &str,
) -> Result<Vec<ThreadNotes>, FixError> {
    let (client, _) = client_for_pr(src, db, pr_id)
        .await
        .map_err(|_| FixError::Offline)?;
    let all = threads::all(&client, pr_id)
        .await
        .map_err(|_| FixError::Offline)?;
    Ok(all
        .into_iter()
        .map(|t| ThreadNotes {
            id: t.id,
            notes: t
                .comments
                .into_iter()
                .enumerate()
                .map(|(i, c)| {
                    let apply = t.new_side && suggestion::only_suggestion(&c.body).is_some();
                    // The words that name an area of an image (U64) are drawn instead.
                    let body = match read_area(&c.body).filter(|_| i == 0) {
                        Some((_, text)) => text.to_string(),
                        None => c.body,
                    };
                    ThreadNote {
                        author: c.author,
                        body,
                        at: c.at,
                        url: c.url,
                        whole: true,
                        apply: apply.then_some(c.id),
                    }
                })
                .collect(),
        })
        .collect())
}

/// Puts the suggestion of `c` into the file in `root`.
fn apply(clone: &Path, root: &Path, c: &Placed) -> Result<Applied, FixError> {
    let new = suggestion::only_suggestion(&c.body).ok_or(FixError::NoSuggestion)?;
    let file = file_in(root, &c.path)?;
    let bytes = std::fs::read(&file).map_err(|_| FixError::NoFile)?;
    let text = String::from_utf8(bytes).map_err(|_| FixError::NoFile)?;
    for p in &c.places {
        // What the lines said when the comment was made.
        if !have_commit(clone, &p.commit) {
            continue;
        }
        let Ok(Some(blob)) = find::blob_at(clone, &p.commit, &c.path) else {
            continue;
        };
        let Ok(git::TextDiff::Text { new: then, .. }) =
            git::text_diff(clone, None, Some(&blob), false)
        else {
            continue;
        };
        let Some(old) = suggestion::lines_of(&then, p.start, p.end) else {
            continue;
        };
        if let Some((out, line)) = suggestion::replace(&text, p.start, &old, &new) {
            std::fs::write(&file, out).map_err(|_| FixError::Write)?;
            return Ok(Applied {
                path: c.path.clone(),
                line,
            });
        }
    }
    Err(FixError::Changed)
}

pub async fn apply_suggestion_with<S: ClientSource>(
    src: &S,
    db: &Arc<Db>,
    pr_id: &str,
    comment_id: &str,
) -> Result<Applied, FixError> {
    let root = worktree(db, pr_id)?;
    let clone = review::load(db, pr_id).map_err(|_| FixError::Local)?.clone;
    let (client, _) = client_for_pr(src, db, pr_id)
        .await
        .map_err(|_| FixError::Offline)?;
    let placed = threads::place(&client, pr_id, comment_id)
        .await
        .map_err(|_| FixError::Offline)?
        .ok_or(FixError::NoSuggestion)?;
    tauri::async_runtime::spawn_blocking(move || apply(&clone, &root, &placed))
        .await
        .map_err(|_| FixError::Local)?
}

/// How the common editors are told a line. Others just open the file.
fn editor_args(program: &str, root: &str, file: &str, line: u32) -> Vec<String> {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    let name = name.to_lowercase();
    let name = [".exe", ".cmd", ".bat", ".sh"]
        .iter()
        .find_map(|e| name.strip_suffix(e))
        .unwrap_or(&name);
    let at = format!("{file}:{line}");
    match name {
        // The folder too, so the file opens in its own project.
        "code" | "code-insiders" | "codium" | "vscodium" | "cursor" | "windsurf" | "positron" => {
            vec![root.into(), "-g".into(), at]
        }
        "zed" | "zeditor" | "subl" | "sublime_text" => vec![root.into(), at],
        "idea" | "idea64" | "webstorm" | "webstorm64" | "pycharm" | "pycharm64" | "phpstorm"
        | "phpstorm64" | "goland" | "goland64" | "rustrover" | "rustrover64" | "clion"
        | "clion64" | "rider" | "rider64" | "rubymine" | "rubymine64" | "studio" => {
            vec!["--line".into(), line.to_string(), file.into()]
        }
        "gvim" | "mvim" | "emacs" | "emacsclient" | "gedit" => {
            vec![format!("+{line}"), file.into()]
        }
        "notepad++" => vec![format!("-n{line}"), file.into()],
        _ => vec![file.into()],
    }
}

pub fn open_in_editor_with(
    db: &Db,
    pr_id: &str,
    path: &str,
    line: u32,
    spawner: &dyn Spawner,
) -> Result<(), FixError> {
    let root = worktree(db, pr_id)?;
    let file = file_in(&root, path)?;
    let saved = get_settings_with(db).map_err(|_| FixError::Local)?;
    let mut words = crate::platform::split_command(&saved.editor).into_iter();
    let program = words.next().ok_or(FixError::Editor)?;
    let (root, file) = (root.to_string_lossy(), file.to_string_lossy());
    let mut args: Vec<String> = words.collect();
    args.extend(editor_args(&program, &root, &file, line.max(1)));
    spawner.spawn(&program, &args).map_err(|_| FixError::Editor)
}

/// The PR's review threads with their comments in full, from GitHub.
#[tauri::command]
#[specta::specta]
pub async fn full_threads(
    db: State<'_, Arc<Db>>,
    pr_id: String,
) -> Result<Vec<ThreadNotes>, FixError> {
    let db = Arc::clone(&db);
    full_threads_with(&SystemClients, &db, &pr_id).await
}

/// Puts the suggested change of a comment into the PR's worktree.
#[tauri::command]
#[specta::specta]
pub async fn apply_suggestion(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    comment_id: String,
) -> Result<Applied, FixError> {
    let db = Arc::clone(&db);
    apply_suggestion_with(&SystemClients, &db, &pr_id, &comment_id).await
}

/// Opens a file of the PR's worktree in the saved editor, at a line.
#[tauri::command]
#[specta::specta]
pub fn open_in_editor(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    path: String,
    line: u32,
) -> Result<(), FixError> {
    open_in_editor_with(&db, &pr_id, &path, line, &SystemSpawner)
}

/// Ticks a thread off in the feedback list, or takes the tick away. Local.
#[tauri::command]
#[specta::specta]
pub fn set_thread_done(
    db: State<'_, Arc<Db>>,
    pr_id: String,
    thread_id: String,
    done: bool,
) -> Result<(), ReviewError> {
    let now = crate::db::writers::now_iso();
    Ok(db.write(|c| store::set_thread_done(c, &pr_id, &thread_id, done.then_some(&now)))?)
}

#[cfg(test)]
#[path = "fix_tests.rs"]
mod fix_tests;
