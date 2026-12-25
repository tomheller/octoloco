//! U77: what the branch map asks a clone: its branches, and how far each is
//! from another. Reads only, apart from a fetch into `refs/octoloco/map/`: no
//! branch, index or working tree of the clone is touched (W1).

use std::collections::HashSet;
use std::path::Path;

use super::cmd::{GitError, git};
use super::review::branch_ok;
use crate::db::viewed::is_git_sha;

const PRS: &str = "refs/octoloco/map/pr/";
const MAIN: &str = "refs/octoloco/map/main";

/// A branch of the clone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    pub sha: String,
}

/// How far a branch is from the default branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Distance {
    /// Commits only the branch has.
    pub ahead: u32,
    /// Commits only the other one has.
    pub behind: u32,
}

/// The clone's own branches, the last committed to first.
pub fn local_branches(clone: &Path) -> Result<Vec<Branch>, GitError> {
    let out = git(
        clone,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(objectname) %(refname)",
            "refs/heads/",
        ],
    )?;
    Ok(out
        .lines()
        .filter_map(|l| {
            let (sha, name) = l.split_once(' ')?;
            Some(Branch {
                name: name.strip_prefix("refs/heads/")?.to_string(),
                sha: sha.to_string(),
            })
        })
        .collect())
}

/// The branches of the clone whose commits are all in `main`.
pub fn merged_branches(clone: &Path, main: &str) -> Result<HashSet<String>, GitError> {
    let merged = format!("--merged={main}");
    let out = git(
        clone,
        &[
            "for-each-ref",
            &merged,
            "--format=%(refname)",
            "refs/heads/",
        ],
    )?;
    Ok(out
        .lines()
        .filter_map(|l| l.strip_prefix("refs/heads/").map(str::to_string))
        .collect())
}

fn commit(clone: &Path, rev: &str) -> Option<String> {
    git(
        clone,
        &["rev-parse", "--verify", "-q", &format!("{rev}^{{commit}}")],
    )
    .ok()
    .map(|s| s.trim().to_string())
}

/// Whether `old` is `new` or behind it.
fn contains(clone: &Path, new: &str, old: &str) -> bool {
    git(clone, &["merge-base", "--is-ancestor", old, new]).is_ok()
}

/// The tip of branch `name` on GitHub, as the clone last heard of it.
pub fn remote_tip(clone: &Path, name: &str) -> Option<String> {
    branch_ok(name)
        .then(|| commit(clone, &format!("refs/remotes/origin/{name}")))
        .flatten()
}

/// The default branch's tip: the newer of the user's fetch and the map's.
pub fn main_tip(clone: &Path, name: &str) -> Option<String> {
    match (remote_tip(clone, name), commit(clone, MAIN)) {
        (Some(theirs), Some(ours)) if contains(clone, &theirs, &ours) => Some(theirs),
        (theirs, ours) => ours.or(theirs),
    }
}

/// A PR's head: the commit the sync knows if the clone has it, else the one
/// the map fetched.
pub fn pr_tip(clone: &Path, number: i32, head: Option<&str>) -> Option<String> {
    head.filter(|h| is_git_sha(h))
        .and_then(|h| commit(clone, h))
        .or_else(|| commit(clone, &format!("{PRS}{number}")))
}

fn number(s: &str) -> Option<u32> {
    s.trim().parse().ok()
}

/// How far `tip` is from `from`; `None` when they share no history.
pub fn distance(clone: &Path, from: &str, tip: &str) -> Option<Distance> {
    git(clone, &["merge-base", from, tip]).ok()?;
    let range = format!("{from}...{tip}");
    let out = git(clone, &["rev-list", "--count", "--left-right", &range]).ok()?;
    let (behind, ahead) = out.trim().split_once('\t')?;
    Some(Distance {
        ahead: number(ahead)?,
        behind: number(behind)?,
    })
}

/// How many steps down the line of `main` the branch `tip` left it: a merge
/// is one step, whatever it brought.
pub fn steps_back(clone: &Path, main: &str, tip: &str) -> Option<u32> {
    let not = format!("^{tip}");
    number(
        &git(
            clone,
            &["rev-list", "--count", "--first-parent", main, &not],
        )
        .ok()?,
    )
}

/// Fetches the default branch and the heads of the given PRs, and forgets
/// those of other PRs. The clone's own `origin/*` stays as it is.
pub fn fetch(clone: &Path, main: &str, prs: &[i32]) -> Result<(), GitError> {
    if !branch_ok(main) {
        return Err(GitError::Layout(
            "the default branch has an odd name".into(),
        ));
    }
    let mut args = vec![
        "fetch".to_string(),
        "--no-tags".into(),
        "--no-recurse-submodules".into(),
        "--refmap=".into(),
        "origin".into(),
        format!("+refs/heads/{main}:{MAIN}"),
    ];
    args.extend(prs.iter().map(|n| format!("+refs/pull/{n}/head:{PRS}{n}")));
    git(clone, &args.iter().map(String::as_str).collect::<Vec<_>>())?;
    let keep: HashSet<String> = prs.iter().map(|n| format!("{PRS}{n}")).collect();
    let all = git(clone, &["for-each-ref", "--format=%(refname)", PRS])?;
    for old in all.lines().filter(|r| !keep.contains(*r)) {
        git(clone, &["update-ref", "-d", old])?;
    }
    Ok(())
}
