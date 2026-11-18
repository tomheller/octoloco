//! The viewer's orgs (S5): the REST read `gh api user/orgs`, paged 100 at a
//! time through exactly the shapes the allow-list pins, parsed into
//! validated org logins. The user picks which of these orgs to enable.

use super::{discovery::login_ok, error::GhError, runner};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

/// Orgs requested per page (GitHub's maximum).
pub const ORGS_PAGE_SIZE: usize = 100;
/// Safety cap on org pagination (10 x 100 orgs).
pub const MAX_ORG_PAGES: u32 = 10;
/// The pinned endpoint without a page number (GitHub serves page 1).
pub const ORGS_FIRST_PAGE: &str = "user/orgs?per_page=100";

/// One org the viewer belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ViewerOrg {
    pub login: String,
}

/// A page number as the allow-list accepts it: ASCII digits only, no
/// leading zero, in `1..=MAX_ORG_PAGES`.
pub fn page_number_ok(n: &str) -> bool {
    !n.is_empty()
        && !n.starts_with('0')
        && n.bytes().all(|b| b.is_ascii_digit())
        && n.parse::<u32>()
            .is_ok_and(|p| (1..=MAX_ORG_PAGES).contains(&p))
}

/// The exact `gh` argument array for one page (1-based).
pub fn orgs_page_args(page: u32) -> Result<Vec<String>, GhError> {
    if !(1..=MAX_ORG_PAGES).contains(&page) {
        return Err(GhError::Forbidden("org page out of range".into()));
    }
    Ok(vec![
        "api".to_string(),
        format!("{ORGS_FIRST_PAGE}&page={page}"),
    ])
}

/// Source of `user/orgs` pages. Separate from `GhClient` so existing
/// clients and fakes keep compiling; `RealGhClient` and `FixtureGhClient`
/// implement both.
#[allow(async_fn_in_trait)]
pub trait OrgsClient {
    /// One page (1-based) of `api user/orgs`, `ORGS_PAGE_SIZE` per page.
    async fn viewer_orgs_page(&self, page: u32) -> Result<Value, GhError>;
}

/// Spawn gh for one page; the allow-list runs inside `runner::run`.
pub async fn run_orgs_page(page: u32) -> Result<Value, GhError> {
    let out = runner::run(&orgs_page_args(page)?).await?;
    serde_json::from_str(&out).map_err(|e| GhError::Parse(e.to_string()))
}

/// Parse one page: a JSON array of org objects, each with a string `login`
/// that is a valid GitHub login. Anything else is a `GhError::Parse`.
pub fn parse_orgs_page(v: &Value) -> Result<Vec<ViewerOrg>, GhError> {
    let arr = v
        .as_array()
        .ok_or_else(|| GhError::Parse("org page is not an array".into()))?;
    arr.iter()
        .map(|o| {
            let login = o
                .as_object()
                .ok_or_else(|| GhError::Parse("org entry is not an object".into()))?
                .get("login")
                .and_then(Value::as_str)
                .ok_or_else(|| GhError::Parse("org entry has no string login".into()))?;
            if !login_ok(login) {
                return Err(GhError::Parse(
                    "org login is not a valid GitHub login".into(),
                ));
            }
            Ok(ViewerOrg {
                login: login.to_string(),
            })
        })
        .collect()
}

/// Every org of the viewer: pages are followed until one is short, at most
/// `MAX_ORG_PAGES`. A page that repeats the previous one (a server stuck on
/// one page) or a run past the cap is a `GhError::Parse`; any error means
/// nothing is returned.
pub async fn fetch_viewer_orgs<C: OrgsClient>(c: &C) -> Result<Vec<ViewerOrg>, GhError> {
    let mut out: Vec<ViewerOrg> = Vec::new();
    let mut prev: Option<Vec<ViewerOrg>> = None;
    for page in 1..=MAX_ORG_PAGES {
        let batch = parse_orgs_page(&c.viewer_orgs_page(page).await?)?;
        if !batch.is_empty() && prev.as_ref() == Some(&batch) {
            return Err(GhError::Parse("org page did not advance".into()));
        }
        if batch.len() > ORGS_PAGE_SIZE {
            return Err(GhError::Parse("org page larger than requested".into()));
        }
        let full = batch.len() == ORGS_PAGE_SIZE;
        out.extend(batch.iter().cloned());
        if !full {
            return Ok(out);
        }
        prev = Some(batch);
    }
    Err(GhError::Parse(format!(
        "more than {MAX_ORG_PAGES} org pages"
    )))
}
