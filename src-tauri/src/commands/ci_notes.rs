//! U73: what failing checks say about the lines of a PR, for the review view.
//! Read from GitHub when a review opens and kept, so it is there offline.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use super::review::ReviewError;
use super::review_draft::client_for_pr;
use super::routing::{ClientSource, SystemClients};
use crate::db::Db;
use crate::db::review as store;
use crate::gh::annotations;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct CiNote {
    pub check: String,
    /// The check on GitHub.
    pub url: Option<String>,
    /// False for a warning.
    pub failure: bool,
    pub path: String,
    /// Lines of the new version, counted from 1.
    pub start: u32,
    pub end: u32,
    pub title: String,
    pub message: String,
}

/// The messages and the commit they are about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct CiNotes {
    pub head: String,
    pub notes: Vec<CiNote>,
}

pub async fn ci_notes_with<S: ClientSource>(
    src: &S,
    db: &Arc<Db>,
    pr_id: &str,
) -> Result<Option<CiNotes>, ReviewError> {
    if let Ok((client, _)) = client_for_pr(src, db, pr_id).await {
        let ignored = db
            .read(|c| Ok(crate::settings::load(c)?.ignored_checks))
            .unwrap_or_default();
        if let Ok((head, found)) = annotations::read(&client, pr_id, &ignored).await {
            let notes: Vec<CiNote> = found
                .into_iter()
                .map(|a| CiNote {
                    check: a.check,
                    url: a.url,
                    failure: a.failure,
                    path: a.path,
                    start: a.start,
                    end: a.end,
                    title: a.title,
                    message: a.message,
                })
                .collect();
            let json = serde_json::to_string(&notes).map_err(|_| ReviewError::Invalid)?;
            db.write(|c| store::set_ci_notes(c, pr_id, &head, &json))?;
            return Ok(Some(CiNotes { head, notes }));
        }
    }
    // GitHub could not be asked: what it said last.
    Ok(db
        .read(|c| store::ci_notes(c, pr_id))?
        .and_then(|(head, json)| {
            Some(CiNotes {
                head,
                notes: serde_json::from_str(&json).ok()?,
            })
        }))
}

/// What the failing checks of the PR's head say about its lines.
#[tauri::command]
#[specta::specta]
pub async fn ci_notes(
    db: State<'_, Arc<Db>>,
    pr_id: String,
) -> Result<Option<CiNotes>, ReviewError> {
    let db = Arc::clone(&db);
    ci_notes_with(&SystemClients, &db, &pr_id).await
}
