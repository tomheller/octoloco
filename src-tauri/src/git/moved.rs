//! U72: blocks a PR only moved, found by matching the lines it adds with the
//! lines it removes, anywhere in it. Leading and trailing space is ignored,
//! so a block that was also indented anew still counts.

use std::collections::HashMap;
use std::path::Path;

use super::cmd::{GitError, git_bytes};
use super::review::FileChange;

/// Fewer lines, or less text in them, say nothing: every file has those.
const LEAST_LINES: usize = 3;
const LEAST_TEXT: usize = 20;
/// A line removed in more places than this (`}`) starts no match.
const MOST_PLACES: usize = 50;
/// Larger PRs are left without marks.
const MOST_LINES: u64 = 100_000;

/// One block: lines counted from 1, each side as an index into the files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    pub from_file: usize,
    pub from_line: u32,
    pub to_file: usize,
    pub to_line: u32,
    pub count: u32,
    /// The lines are equal but for the space around them.
    pub reindented: bool,
    /// It stayed where it was: only the space around the lines changed.
    pub in_place: bool,
}

struct Line {
    file: usize,
    /// Which stretch of changes it is in, over all files.
    hunk: usize,
    line: u32,
    text: String,
}

/// The lines a diff without context removes and adds. `None` when it does not
/// list exactly the `files` it should.
fn parse(diff: &str, files: usize) -> Option<(Vec<Line>, Vec<Line>)> {
    let (mut old, mut new) = (Vec::new(), Vec::new());
    let (mut seen, mut hunk) = (0usize, 0usize);
    let (mut a, mut b) = (0u32, 0u32);
    let mut inside = false;
    for l in diff.split('\n') {
        if l.starts_with("diff --git ") {
            seen += 1;
            inside = false;
        } else if let Some(h) = l.strip_prefix("@@ -") {
            let mut f = h.split(' ');
            let start = |s: &str| s.split(',').next().and_then(|n| n.parse::<u32>().ok());
            a = start(f.next()?)?;
            b = start(f.next()?.strip_prefix('+')?)?;
            hunk += 1;
            inside = true;
        } else if inside {
            let (list, at) = match l.as_bytes().first() {
                Some(b'-') => (&mut old, &mut a),
                Some(b'+') => (&mut new, &mut b),
                _ => continue,
            };
            list.push(Line {
                file: seen.checked_sub(1)?,
                hunk,
                line: *at,
                text: l[1..].to_string(),
            });
            *at += 1;
        }
    }
    (seen == files).then_some((old, new))
}

fn find(old: &[Line], new: &[Line]) -> Vec<Moved> {
    let mut places: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, l) in old.iter().enumerate() {
        let t = l.text.trim();
        if !t.is_empty() {
            places.entry(t).or_default().push(i);
        }
    }
    let same = |i: usize, j: usize| old[i].text.trim() == new[j].text.trim();
    let mut taken = vec![false; old.len()];
    let mut out = Vec::new();
    let mut j = 0;
    // No added line before this one is free.
    let mut free = 0;
    while j < new.len() {
        let mut best: Option<(usize, usize, usize)> = None;
        let starts = places
            .get(new[j].text.trim())
            .filter(|p| p.len() <= MOST_PLACES);
        for &i in starts.into_iter().flatten() {
            if taken[i] {
                continue;
            }
            // A `}` before the first telling line belongs to the block too.
            let mut back = 0;
            while i > back
                && j > free + back
                && old[i - back - 1].hunk == old[i].hunk
                && new[j - back - 1].hunk == new[j].hunk
                && !taken[i - back - 1]
                && same(i - back - 1, j - back - 1)
            {
                back += 1;
            }
            let mut n = 1;
            while i + n < old.len()
                && j + n < new.len()
                && old[i + n].hunk == old[i].hunk
                && new[j + n].hunk == new[j].hunk
                && !taken[i + n]
                && same(i + n, j + n)
            {
                n += 1;
            }
            let near = |b: (usize, usize, usize)| old[b.0].file == new[j].file;
            let this = (i - back, j - back, n + back);
            if best.is_none_or(|b| this.2 > b.2 || (this.2 == b.2 && near(this) && !near(b))) {
                best = Some(this);
            }
        }
        let Some((i, start, n)) = best.filter(|&(i, _, n)| {
            let text = old[i..i + n]
                .iter()
                .flat_map(|l| l.text.chars())
                .filter(|c| c.is_alphanumeric())
                .take(LEAST_TEXT)
                .count();
            n >= LEAST_LINES && text >= LEAST_TEXT
        }) else {
            j += 1;
            continue;
        };
        taken[i..i + n].fill(true);
        out.push(Moved {
            from_file: old[i].file,
            from_line: old[i].line,
            to_file: new[start].file,
            to_line: new[start].line,
            count: u32::try_from(n).unwrap_or(u32::MAX),
            reindented: (0..n).any(|k| old[i + k].text != new[start + k].text),
            in_place: old[i].hunk == new[start].hunk,
        });
        j = start + n;
        free = j;
    }
    out
}

/// The blocks moved between commits `from` and `to`, whose changes are `files`.
pub fn moved(
    clone: &Path,
    from: &str,
    to: &str,
    files: &[FileChange],
) -> Result<Vec<Moved>, GitError> {
    let lines: u64 = files
        .iter()
        .map(|f| u64::from(f.additions) + u64::from(f.deletions))
        .sum();
    if lines > MOST_LINES {
        return Ok(Vec::new());
    }
    let out = git_bytes(
        clone,
        &[
            "diff",
            "-M",
            "-U0",
            "--histogram",
            "--inter-hunk-context=0",
            "--no-relative",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--submodule=short",
            "--ignore-submodules=none",
            from,
            to,
            "--",
        ],
    )?;
    Ok(parse(&String::from_utf8_lossy(&out), files.len())
        .map(|(old, new)| find(&old, &new))
        .unwrap_or_default())
}

#[cfg(test)]
#[path = "moved_tests.rs"]
mod moved_tests;
