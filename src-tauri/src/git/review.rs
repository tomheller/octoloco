//! A PR's changes read from the local clone (U58 to U61). Everything here
//! writes only objects and refs under `refs/octoloco/review/`: no branch,
//! index or working tree of the clone is touched, and nothing is pushed.
//!
//! Files are compared as blobs, so a rename, an odd path or the user's own
//! diff settings never change what is shown.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::cmd::{GitError, git, git_bytes};
use crate::db::viewed::is_git_sha;

/// Most bytes of one side shown as text.
pub const MAX_TEXT: u64 = 4 * 1024 * 1024;
/// Most bytes of one image.
pub const MAX_IMAGE: u64 = 32 * 1024 * 1024;

const GITLINK: &str = "160000";

fn head_ref(n: i64) -> String {
    format!("refs/octoloco/review/{n}/head")
}
fn base_ref(n: i64) -> String {
    format!("refs/octoloco/review/{n}/base")
}
fn reviewed_ref(n: i64) -> String {
    format!("refs/octoloco/review/{n}/reviewed")
}

/// The commit `rev` names, if the clone has it.
fn commit(clone: &Path, rev: &str) -> Option<String> {
    git(
        clone,
        &["rev-parse", "--verify", "-q", &format!("{rev}^{{commit}}")],
    )
    .ok()
    .map(|s| s.trim().to_string())
}

/// A branch name safe inside a refspec.
pub(super) fn branch_ok(b: &str) -> bool {
    !b.is_empty() && b.len() <= 255 && !b.chars().any(|c| c.is_control() || " :~^?*[\\".contains(c))
}

/// The PR's head and base branch tips in the clone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tips {
    pub head: String,
    pub base: String,
}

/// The tips fetched before, if both are still there.
pub fn local_tips(clone: &Path, number: i64) -> Option<Tips> {
    Some(Tips {
        head: commit(clone, &head_ref(number))?,
        base: commit(clone, &base_ref(number))?,
    })
}

/// Fetches PR `number`'s head and its base branch.
pub fn fetch_tips(clone: &Path, number: i64, base: &str) -> Result<Tips, GitError> {
    if !branch_ok(base) {
        return Err(GitError::Layout("the base branch has an odd name".into()));
    }
    let head = format!("+refs/pull/{number}/head:{}", head_ref(number));
    let base = format!("+refs/heads/{base}:{}", base_ref(number));
    git(
        clone,
        &[
            "fetch",
            "--no-tags",
            "--no-recurse-submodules",
            // Leaves the clone's own origin/* alone.
            "--refmap=",
            "origin",
            &head,
            &base,
        ],
    )?;
    local_tips(clone, number).ok_or_else(|| GitError::Failed {
        op: "fetch".into(),
        stderr: "the fetched commits are missing".into(),
    })
}

/// Keeps the reviewed commit from being cleaned up after a force push.
pub fn keep_reviewed(clone: &Path, number: i64, sha: &str) -> Result<(), GitError> {
    git(clone, &["update-ref", &reviewed_ref(number), sha]).map(drop)
}

/// Whether the clone has commit `sha`, fetching it by name when it does not.
pub fn have_commit(clone: &Path, sha: &str) -> bool {
    if !is_git_sha(sha) {
        return false;
    }
    commit(clone, sha).is_some()
        || (git(
            clone,
            &[
                "fetch",
                "--no-tags",
                "--no-recurse-submodules",
                // Leaves the clone's own origin/* alone.
                "--refmap=",
                "origin",
                sha,
            ],
        )
        .is_ok()
            && commit(clone, sha).is_some())
}

/// Where `head` branched off `base`.
pub fn merge_base(clone: &Path, base: &str, head: &str) -> Result<String, GitError> {
    Ok(git(clone, &["merge-base", base, head])?.trim().to_string())
}

/// The base branch just before a merge commit brought `head` into it. `None`
/// when none did: not merged, or merged without a merge commit.
pub fn base_before_merge(clone: &Path, base: &str, head: &str) -> Option<String> {
    let range = format!("{head}..{base}");
    let merges = git(
        clone,
        &[
            "rev-list",
            "--ancestry-path",
            "--merges",
            "--topo-order",
            "--reverse",
            &range,
        ],
    )
    .ok()?;
    // A branch started from `head` may have merges of its own first; their
    // first parent has `head` already.
    merges.lines().take(20).find_map(|m| {
        let before = commit(clone, &format!("{m}^1"))?;
        let from = merge_base(clone, &before, head).ok()?;
        (from != head).then_some(before)
    })
}

/// One changed file. A side that does not exist has no blob.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    pub path: String,
    /// The path before a rename.
    pub old_path: Option<String>,
    /// added, modified, removed or renamed.
    pub status: &'static str,
    pub old_blob: Option<String>,
    pub new_blob: Option<String>,
    pub additions: u32,
    pub deletions: u32,
    pub binary: bool,
    pub submodule: bool,
}

/// The files that differ between two commits or trees.
pub fn changed_files(clone: &Path, from: &str, to: &str) -> Result<Vec<FileChange>, GitError> {
    let out = git_bytes(
        clone,
        &[
            "diff",
            "--raw",
            "--numstat",
            "-z",
            "-M",
            "--no-abbrev",
            "--no-relative",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--ignore-submodules=none",
            from,
            to,
            "--",
        ],
    )?;
    parse_raw(&out).ok_or_else(|| GitError::Failed {
        op: "diff".into(),
        stderr: "unexpected output".into(),
    })
}

/// Parses `git diff --raw --numstat -z`: all raw records, then all counts.
fn parse_raw(out: &[u8]) -> Option<Vec<FileChange>> {
    let mut parts = out
        .split(|b| *b == 0)
        .map(|p| String::from_utf8_lossy(p).into_owned());
    let mut files: Vec<FileChange> = Vec::new();
    let mut index = HashMap::new();
    while let Some(rec) = parts.next() {
        if rec.is_empty() {
            continue;
        }
        if let Some(raw) = rec.strip_prefix(':') {
            let f: Vec<&str> = raw.split(' ').collect();
            let [old_mode, new_mode, old, new, status] = f.as_slice() else {
                return None;
            };
            let first = parts.next()?;
            let moved = status.starts_with(['R', 'C']);
            let path = if moved { parts.next()? } else { first.clone() };
            let blob = |s: &str| (!s.bytes().all(|b| b == b'0')).then(|| s.to_string());
            index.insert(path.clone(), files.len());
            files.push(FileChange {
                path,
                old_path: moved.then_some(first),
                status: match status.as_bytes().first()? {
                    b'A' => "added",
                    b'D' => "removed",
                    b'R' | b'C' => "renamed",
                    _ => "modified",
                },
                old_blob: blob(old),
                new_blob: blob(new),
                additions: 0,
                deletions: 0,
                binary: false,
                submodule: *old_mode == GITLINK || *new_mode == GITLINK,
            });
        } else {
            let mut f = rec.splitn(3, '\t');
            let (add, del, path) = (f.next()?, f.next()?, f.next()?);
            let path = if path.is_empty() {
                parts.next()?;
                parts.next()?
            } else {
                path.to_string()
            };
            if let Some(f) = index.get(&path).and_then(|i| files.get_mut(*i)) {
                f.binary = add == "-";
                f.additions = add.parse().unwrap_or(0);
                f.deletions = del.parse().unwrap_or(0);
            }
        }
    }
    Some(files)
}

/// What changed from `reviewed` to `head`, and whether it is exact.
///
/// When the branch moved to another base in between (a rebase, or a merge of
/// the base branch), the reviewed version is first replayed onto the new base
/// in memory, so what others changed on the base branch is left out. When git
/// cannot do that cleanly the two versions are compared as they are, limited
/// to the PR's own files, and the answer is marked inexact.
pub fn changed_since(
    clone: &Path,
    base_tip: &str,
    reviewed: &str,
    head: &str,
) -> Result<(Vec<FileChange>, bool), GitError> {
    let old_base = merge_base(clone, base_tip, reviewed)?;
    let new_base = merge_base(clone, base_tip, head)?;
    if old_base == new_base {
        return Ok((changed_files(clone, reviewed, head)?, true));
    }
    let replayed = git(
        clone,
        &[
            "merge-tree",
            "--write-tree",
            "--no-messages",
            &format!("--merge-base={old_base}"),
            &new_base,
            reviewed,
        ],
    );
    if let Ok(tree) = replayed
        && let Some(tree) = tree.lines().next().filter(|t| is_git_sha(t))
    {
        return Ok((changed_files(clone, tree, head)?, true));
    }
    let mut own: Vec<String> = Vec::new();
    for f in changed_files(clone, &old_base, reviewed)?
        .into_iter()
        .chain(changed_files(clone, &new_base, head)?)
    {
        own.push(f.path);
        own.extend(f.old_path);
    }
    let mut files = changed_files(clone, reviewed, head)?;
    files.retain(|f| own.contains(&f.path) || f.old_path.as_ref().is_some_and(|p| own.contains(p)));
    Ok((files, false))
}

/// One changed stretch: lines `old_start..` of the old text became lines
/// `new_start..` of the new one (counted from 0). All other lines are equal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextDiff {
    Text {
        old: String,
        new: String,
        changes: Vec<Change>,
    },
    Binary,
    TooLarge,
}

fn blob_size(clone: &Path, blob: &str) -> Result<u64, GitError> {
    if !is_git_sha(blob) {
        return Err(GitError::Layout("not a git object name".into()));
    }
    git(clone, &["cat-file", "-s", blob])?
        .trim()
        .parse()
        .map_err(|_| GitError::Layout("no object size".into()))
}

fn blob(clone: &Path, blob: &str) -> Result<Vec<u8>, GitError> {
    git_bytes(clone, &["cat-file", "blob", blob])
}

fn line_count(s: &str) -> u32 {
    let n = s.matches('\n').count() + usize::from(!s.is_empty() && !s.ends_with('\n'));
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Both versions of a file and where they differ.
pub fn text_diff(
    clone: &Path,
    old: Option<&str>,
    new: Option<&str>,
    ignore_whitespace: bool,
) -> Result<TextDiff, GitError> {
    let mut texts = [String::new(), String::new()];
    for (text, sha) in texts.iter_mut().zip([old, new]) {
        let Some(sha) = sha else { continue };
        if blob_size(clone, sha)? > MAX_TEXT {
            return Ok(TextDiff::TooLarge);
        }
        let bytes = blob(clone, sha)?;
        // As git decides it: a NUL near the start.
        if bytes.iter().take(8000).any(|b| *b == 0) {
            return Ok(TextDiff::Binary);
        }
        *text = String::from_utf8_lossy(&bytes).into_owned();
    }
    let [old_text, new_text] = texts;
    let changes = match (old, new) {
        (Some(a), Some(b)) if a == b => Vec::new(),
        (Some(a), Some(b)) => {
            let mut args = vec![
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
                "--text",
                "--histogram",
                "--inter-hunk-context=0",
                "-U0",
            ];
            if ignore_whitespace {
                args.push("-w");
            }
            args.extend([a, b, "--"]);
            parse_hunks(&git(clone, &args)?)
        }
        _ => {
            let (o, n) = (line_count(&old_text), line_count(&new_text));
            if o + n == 0 {
                Vec::new()
            } else {
                vec![Change {
                    old_start: 0,
                    old_count: o,
                    new_start: 0,
                    new_count: n,
                }]
            }
        }
    };
    Ok(TextDiff::Text {
        old: old_text,
        new: new_text,
        changes,
    })
}

/// Lines around a change that GitHub shows, and so takes comments on.
const CONTEXT: u32 = 3;

/// The parts of a file GitHub takes comments on: its changes with three lines
/// around each, joined where they meet. In the order of the file.
pub fn comment_hunks(changes: &[Change], old: &str, new: &str) -> Vec<Change> {
    let (old_lines, new_lines) = (line_count(old), line_count(new));
    let mut out: Vec<Change> = Vec::new();
    for c in changes {
        let before = CONTEXT.min(c.old_start).min(c.new_start);
        let (old_start, new_start) = (c.old_start - before, c.new_start - before);
        let old_end = (c.old_start + c.old_count + CONTEXT).min(old_lines);
        let new_end = (c.new_start + c.new_count + CONTEXT).min(new_lines);
        match out.last_mut() {
            Some(p) if old_start <= p.old_start + p.old_count => {
                p.old_count = old_end - p.old_start;
                p.new_count = new_end - p.new_start;
            }
            _ => out.push(Change {
                old_start,
                old_count: old_end - old_start,
                new_start,
                new_count: new_end - new_start,
            }),
        }
    }
    out
}

/// Where a line of the old text is in the new one; `None` when it changed.
pub fn moved_line(changes: &[Change], line: u32) -> Option<u32> {
    let mut at = line;
    for c in changes {
        if line < c.old_start {
            break;
        }
        if line < c.old_start + c.old_count {
            return None;
        }
        at = line - (c.old_start + c.old_count) + c.new_start + c.new_count;
    }
    Some(at)
}

/// The `@@ -a,b +c,d @@` headers of a diff without context.
fn parse_hunks(diff: &str) -> Vec<Change> {
    let range = |s: &str| -> Option<(u32, u32)> {
        let (start, count) = match s.split_once(',') {
            Some((a, b)) => (a.parse::<u32>().ok()?, b.parse().ok()?),
            None => (s.parse().ok()?, 1),
        };
        // With no lines on this side git names the line before the place.
        Some((if count == 0 { start } else { start - 1 }, count))
    };
    diff.lines()
        .filter_map(|l| {
            let mut f = l.strip_prefix("@@ -")?.split(' ');
            let (old_start, old_count) = range(f.next()?)?;
            let (new_start, new_count) = range(f.next()?.strip_prefix('+')?)?;
            Some(Change {
                old_start,
                old_count,
                new_start,
                new_count,
            })
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Image {
    Bytes(Vec<u8>),
    TooLarge,
    /// Stored in Git LFS and not downloaded to the clone.
    Lfs,
}

/// The object id a Git LFS pointer file names.
fn lfs_oid(bytes: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(bytes.get(..bytes.len().min(1024))?).ok()?;
    if !text.starts_with("version https://git-lfs.github.com/spec/") {
        return None;
    }
    text.lines()
        .find_map(|l| l.strip_prefix("oid sha256:"))
        .filter(|o| o.len() == 64 && is_git_sha(o))
}

/// The bytes of an image, following a Git LFS pointer to its local copy.
pub fn image(clone: &Path, sha: &str) -> Result<Image, GitError> {
    if blob_size(clone, sha)? > MAX_IMAGE {
        return Ok(Image::TooLarge);
    }
    let bytes = blob(clone, sha)?;
    let Some(oid) = lfs_oid(&bytes) else {
        return Ok(Image::Bytes(bytes));
    };
    let common = git(clone, &["rev-parse", "--git-common-dir"])?;
    let file: PathBuf = clone
        .join(common.trim())
        .join("lfs/objects")
        .join(&oid[..2])
        .join(&oid[2..4])
        .join(oid);
    Ok(match std::fs::metadata(&file) {
        Ok(m) if m.len() > MAX_IMAGE => Image::TooLarge,
        Ok(_) => std::fs::read(&file).map_or(Image::Lfs, Image::Bytes),
        Err(_) => Image::Lfs,
    })
}

#[cfg(test)]
#[path = "review_tests.rs"]
mod review_tests;
