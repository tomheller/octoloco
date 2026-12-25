//! What an assistant can do (U82): read what the app has about a PR, and
//! stage comments. The answers are text for a language model; a failure says
//! what to do about it. Private notes, unsent comments of the user and
//! anything outside a stored PR are never shown.

use std::fmt::Write as _;

use rusqlite::OptionalExtension;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::commands::detail::get_pr_detail_with;
use crate::commands::inbox::{self, Bucket};
use crate::commands::review::{self, RepoFile, ReviewError, ReviewFile};
use crate::commands::review_draft::{self as draft, Anchor, DraftInput, LineSpot, ReviewThread};
use crate::db::{Db, review as store};
use crate::git::review::{self as git, Change, TextDiff};

type Out = Result<String, String>;

/// Rows of code in one answer.
const ROWS: usize = 1000;
/// Characters of code in one answer, for files with long lines.
const CHARS: usize = 60_000;
/// Characters of one row; a minified file has endless ones.
const LONGEST: usize = 500;
/// Characters of one description or comment.
const LONGEST_TEXT: usize = 10_000;
/// Comments staged and unchecked on one PR.
const MOST_STAGED: usize = 50;

const NAMES: [&str; 8] = [
    "list_prs",
    "read_pr",
    "read_diff",
    "read_file",
    "search_code",
    "stage_comment",
    "list_staged_comments",
    "remove_staged_comment",
];

pub fn exists(name: &str) -> bool {
    NAMES.contains(&name)
}

pub fn list() -> Value {
    let pr = json!({ "type": "string", "description": "The pull request, as owner/repo#123 or its GitHub URL." });
    let tool = |name: &str, title: &str, what: &str, props: Value, required: Value| {
        let stages = name == "stage_comment";
        let removes = name == "remove_staged_comment";
        json!({
            "name": name,
            "title": title,
            "description": what,
            "inputSchema": { "type": "object", "properties": props, "required": required, "additionalProperties": false },
            "annotations": {
                "title": title,
                "readOnlyHint": !stages && !removes,
                "destructiveHint": removes,
                "idempotentHint": !stages,
                "openWorldHint": false,
            },
        })
    };
    json!([
        tool(
            "list_prs",
            "List pull requests",
            "Lists pull requests in the user's inbox. By default those that wait for the user.",
            json!({ "list": { "type": "string", "enum": ["needs_me", "waiting", "pinned"], "description": "needs_me: the user is asked to act. waiting: others are. pinned: kept at hand by the user." } }),
            json!([])
        ),
        tool(
            "read_pr",
            "Read a pull request",
            "What a pull request is about: its description, failing checks, conversation, review threads and changed files in a good reading order. Also the head commit, which stage_comment needs.",
            json!({ "pr": pr }),
            json!(["pr"])
        ),
        tool(
            "read_diff",
            "Read a file's changes",
            "The changes of one file, with line numbers. Every numbered line shown can take a comment.",
            json!({
                "pr": pr,
                "path": { "type": "string", "description": "A path from read_pr." },
                "from_row": { "type": "integer", "minimum": 1, "description": "Where to go on when an earlier answer said there is more." },
            }),
            json!(["pr", "path"])
        ),
        tool(
            "read_file",
            "Read a whole file",
            "Any text file of the repo as it is in the pull request, also one it does not change.",
            json!({
                "pr": pr,
                "path": { "type": "string" },
                "from_line": { "type": "integer", "minimum": 1 },
            }),
            json!(["pr", "path"])
        ),
        tool(
            "search_code",
            "Search the repo",
            "Finds text in all files of the repo as they are in the pull request, likely definitions first.",
            json!({
                "pr": pr,
                "text": { "type": "string", "minLength": 2, "maxLength": 200, "description": "Plain text within one line, not a pattern." },
                "whole_word": { "type": "boolean" },
            }),
            json!(["pr", "text"])
        ),
        tool(
            "stage_comment",
            "Stage a review comment",
            "Proposes a review comment. It appears in Octoloco for the user to check, change, add to their review or delete. Nothing is sent to GitHub. Without a line it is about the whole file.",
            json!({
                "pr": pr,
                "head": { "type": "string", "minLength": 7, "description": "The head commit from read_pr or read_diff, so that the lines are those you read." },
                "path": { "type": "string", "description": "A file the pull request changes." },
                "body": { "type": "string", "description": "The comment, in Markdown. One point, short and specific." },
                "line": { "type": "integer", "minimum": 1, "description": "The line it is about, or the last of several." },
                "start_line": { "type": "integer", "minimum": 1, "description": "The first line, when it is about several." },
                "side": { "type": "string", "enum": ["new", "old"], "description": "Which version the line numbers are of. new unless it is about a removed line." },
                "suggestion": { "type": "string", "description": "Code to put in place of exactly these lines, with their indentation. New side only." },
            }),
            json!(["pr", "head", "path", "body"])
        ),
        tool(
            "list_staged_comments",
            "List staged comments",
            "The comments staged on a pull request that the user has not checked yet.",
            json!({ "pr": pr }),
            json!(["pr"])
        ),
        tool(
            "remove_staged_comment",
            "Remove a staged comment",
            "Takes back a staged comment that the user has not checked yet.",
            json!({ "pr": pr, "id": { "type": "integer", "minimum": 1 } }),
            json!(["pr", "id"])
        ),
    ])
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListArgs {
    list: Option<ListName>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum ListName {
    NeedsMe,
    Waiting,
    Pinned,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PrArgs {
    pr: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DiffArgs {
    pr: String,
    path: String,
    from_row: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileArgs {
    pr: String,
    path: String,
    from_line: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchArgs {
    pr: String,
    text: String,
    #[serde(default)]
    whole_word: bool,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Side {
    New,
    Old,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StageArgs {
    pr: String,
    head: String,
    path: String,
    body: String,
    line: Option<u32>,
    start_line: Option<u32>,
    side: Option<Side>,
    suggestion: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RemoveArgs {
    pr: String,
    id: u32,
}

/// Runs a tool that [`exists`]; `client` is who asks.
pub fn call(db: &Db, name: &str, args: &Value, client: &str) -> Out {
    match name {
        "list_prs" => list_prs(db, &read(args)?),
        "read_pr" => read_pr(db, &read(args)?),
        "read_diff" => read_diff(db, &read(args)?),
        "read_file" => read_file(db, &read(args)?),
        "search_code" => search_code(db, &read(args)?),
        "stage_comment" => stage_comment(db, &read(args)?, client),
        "list_staged_comments" => list_staged(db, &read(args)?),
        "remove_staged_comment" => remove_staged(db, &read(args)?),
        _ => Err("No such tool.".into()),
    }
}

fn read<T: DeserializeOwned>(args: &Value) -> Result<T, String> {
    serde_json::from_value(args.clone()).map_err(|e| format!("Wrong arguments: {e}"))
}

fn no_data<E>(_: E) -> String {
    "Octoloco's data could not be read. Try again in a moment.".into()
}

fn why(e: ReviewError) -> String {
    match e {
        ReviewError::UnknownPr => NO_PR,
        ReviewError::NotCloned => {
            "This repo has no clone on the user's machine, so its code cannot be read. Ask the user to open the review in Octoloco once and clone it there."
        }
        ReviewError::GitMissing => "git is not installed on the user's machine.",
        ReviewError::Fetch => {
            "The pull request could not be fetched into the local clone. The connection or git's access to the repo may be missing."
        }
        ReviewError::NoBase => "The base branch of this pull request is unknown in the local clone.",
        ReviewError::Git => "git could not read the changes from the local clone.",
        ReviewError::Invalid => "That could not be found or is not allowed. Check the arguments.",
        ReviewError::Database => return no_data(()),
    }
    .into()
}

const NO_PR: &str =
    "Octoloco does not have this pull request. Use list_prs, or ask the user to sync.";

/// "owner/repo" and the number, from either way to name a PR.
fn parse_pr(name: &str) -> Option<(String, i64)> {
    let name = name.trim();
    let (repo, number) = match name.split_once("://") {
        Some((_, rest)) => {
            let mut p = rest.split(['/', '?', '#']).skip(1);
            let (owner, repo) = (p.next()?, p.next()?);
            if p.next()? != "pull" {
                return None;
            }
            (format!("{owner}/{repo}"), p.next()?)
        }
        None => {
            let (repo, number) = name.split_once('#')?;
            (repo.to_string(), number)
        }
    };
    Some((repo, number.parse().ok()?))
}

fn find_pr(db: &Db, name: &str) -> Result<String, String> {
    let (repo, number) =
        parse_pr(name).ok_or("Name the pull request as owner/repo#123 or by its GitHub URL.")?;
    db.read(|c| {
        Ok(c.query_row(
            "SELECT p.node_id FROM pull_request p JOIN repo r ON r.id = p.repo_id
              WHERE r.full_name = ?1 COLLATE NOCASE AND p.number = ?2",
            rusqlite::params![repo, number],
            |r| r.get(0),
        )
        .optional()?)
    })
    .map_err(no_data)?
    .ok_or_else(|| NO_PR.into())
}

fn short(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((at, _)) => format!("{}… (cut)", &text[..at]),
        None => text.into(),
    }
}

fn quoted(text: &str) -> String {
    short(text.trim(), LONGEST_TEXT)
        .lines()
        .map(|l| format!("> {l}\n"))
        .collect()
}

fn who(login: Option<&str>) -> &str {
    login.unwrap_or("unknown")
}

fn list_prs(db: &Db, a: &ListArgs) -> Out {
    let bucket = match a.list {
        None | Some(ListName::NeedsMe) => Bucket::NeedsMe,
        Some(ListName::Waiting) => Bucket::Waiting,
        Some(ListName::Pinned) => Bucket::Pinned,
    };
    let rows = inbox::inbox_list_with(db, bucket, None).map_err(no_data)?;
    if rows.is_empty() {
        return Ok("No pull requests in this list.".into());
    }
    let mut out = String::new();
    for r in &rows {
        let _ = write!(
            out,
            "{}#{} \"{}\" by {}, {}",
            r.repo_full_name,
            r.number,
            short(&r.title, 200),
            who(r.author_login.as_deref()),
            r.reason,
        );
        if let (Some(a), Some(d)) = (r.additions, r.deletions) {
            let _ = write!(out, ", +{a} -{d}");
        }
        if r.is_draft {
            out.push_str(", draft");
        }
        out.push('\n');
    }
    Ok(out)
}

fn place(a: &Anchor) -> String {
    match a {
        Anchor::File => "whole file".into(),
        Anchor::Area(_) => "an area of the image".into(),
        Anchor::Lines { start, end } => {
            let side = |s: &LineSpot| if s.old { "old" } else { "new" };
            if start == end {
                format!("{} line {}", side(end), end.line)
            } else {
                format!(
                    "{} line {} to {} line {}",
                    side(start),
                    start.line,
                    side(end),
                    end.line
                )
            }
        }
    }
}

fn thread(out: &mut String, t: &ReviewThread) {
    let state = match (t.resolved, t.outdated) {
        (true, _) => ", resolved",
        (_, true) => ", outdated",
        _ => "",
    };
    let _ = writeln!(out, "{} ({}{state})", t.path, place(&t.anchor));
    for n in &t.notes {
        let _ = writeln!(out, "{}:", who(n.author.as_deref()));
        out.push_str(&quoted(&n.body));
    }
    out.push('\n');
}

fn read_pr(db: &Db, a: &PrArgs) -> Out {
    let id = find_pr(db, &a.pr)?;
    let d = get_pr_detail_with(db, &id).map_err(no_data)?;
    let threads = db.read(|c| draft::threads(c, &id)).map_err(no_data)?;
    // The code may be out of reach; what people wrote is still worth having.
    let changed = review::changed(db, &id);
    let s = &d.summary;
    let mut out = format!(
        "{}#{} \"{}\" by {}\nState: {}{}, into {}\n",
        s.repo_full_name,
        s.number,
        s.title,
        who(s.author_login.as_deref()),
        s.state,
        if s.is_draft { " (draft)" } else { "" },
        s.base_ref.as_deref().unwrap_or("an unknown branch"),
    );
    if let Ok(c) = &changed {
        let _ = writeln!(out, "Head commit: {}", c.head);
        if c.offline {
            out.push_str(
                "GitHub could not be reached: this is the version fetched before, maybe not the newest.\n",
            );
        }
    }
    out.push_str("\nDescription:\n");
    match s.body.as_deref().filter(|b| !b.trim().is_empty()) {
        Some(b) => out.push_str(&quoted(b)),
        None => out.push_str("(none)\n"),
    }
    let failing: Vec<&str> = d
        .check_runs
        .iter()
        .filter(|c| s.head_sha.as_deref() == Some(c.head_sha.as_str()))
        .filter(|c| {
            matches!(
                c.conclusion.as_deref(),
                Some("FAILURE" | "TIMED_OUT" | "ERROR" | "STARTUP_FAILURE")
            )
        })
        .map(|c| c.name.as_str())
        .collect();
    if !failing.is_empty() {
        let _ = writeln!(out, "\nFailing checks: {}", failing.join(", "));
    }
    if !d.talk.said.is_empty() {
        out.push_str("\nConversation, oldest first:\n");
        for t in &d.talk.said {
            let review = t.review.as_deref().map(|r| format!(" ({r})"));
            let _ = writeln!(
                out,
                "{}{}:",
                who(t.author_login.as_deref()),
                review.unwrap_or_default()
            );
            out.push_str(&quoted(&t.body));
        }
    }
    if !threads.is_empty() {
        out.push_str(
            "\nReview threads (long comments may be cut). Do not repeat what is said here:\n",
        );
        for t in &threads {
            thread(&mut out, t);
        }
    }
    match changed {
        Ok(c) => {
            let _ = writeln!(out, "\nChanged files, in reading order: {}", c.files.len());
            for f in &c.files {
                out.push_str(&file_row(f));
            }
        }
        Err(e) => {
            let _ = writeln!(out, "\nThe changes cannot be read: {}", why(e));
        }
    }
    Ok(out)
}

fn file_row(f: &ReviewFile) -> String {
    let from = f.old_path.as_deref().map(|o| format!(" from {o}"));
    let sort = match (f.submodule, f.binary) {
        (true, _) => ", submodule",
        (_, true) => ", binary",
        _ => "",
    };
    format!(
        "{} ({}{}, {}, +{} -{}{sort})\n",
        f.path,
        f.status,
        from.unwrap_or_default(),
        f.kind,
        f.additions,
        f.deletions
    )
}

/// The changes with the lines around them, each with its numbers.
fn diff_rows(old: &str, new: &str, changes: &[Change]) -> Vec<String> {
    let (o, n): (Vec<_>, Vec<_>) = (old.lines().collect(), new.lines().collect());
    let text = |lines: &[&str], i: u32| short(lines.get(i as usize).unwrap_or(&""), LONGEST);
    let mut rows = Vec::new();
    for h in git::comment_hunks(changes, old, new) {
        let (mut i, mut j) = (h.old_start, h.new_start);
        let (old_end, new_end) = (h.old_start + h.old_count, h.new_start + h.new_count);
        rows.push(format!("@@ old line {}, new line {} @@", i + 1, j + 1));
        let same = |rows: &mut Vec<String>, i: &mut u32, j: &mut u32, to: u32| {
            while *i < to {
                rows.push(format!("{:>6} {:>6}   {}", *i + 1, *j + 1, text(&n, *j)));
                *i += 1;
                *j += 1;
            }
        };
        for c in changes
            .iter()
            .filter(|c| c.old_start >= h.old_start && c.old_start + c.old_count <= old_end)
            .filter(|c| c.new_start >= h.new_start && c.new_start + c.new_count <= new_end)
        {
            same(&mut rows, &mut i, &mut j, c.old_start);
            for _ in 0..c.old_count {
                rows.push(format!("{:>6} {:>6} - {}", i + 1, "", text(&o, i)));
                i += 1;
            }
            for _ in 0..c.new_count {
                rows.push(format!("{:>6} {:>6} + {}", "", j + 1, text(&n, j)));
                j += 1;
            }
        }
        same(&mut rows, &mut i, &mut j, old_end);
    }
    rows
}

/// As many rows from `from` (counted from 1) as fit in one answer.
fn page(rows: &[String], from: Option<usize>, param: &str) -> Out {
    let start = from.unwrap_or(1).max(1) - 1;
    if start > 0 && start >= rows.len() {
        return Err(format!("There are only {} rows.", rows.len()));
    }
    let mut out = String::new();
    let mut at = start;
    while at < rows.len() && at - start < ROWS && out.len() < CHARS {
        out.push_str(&rows[at]);
        out.push('\n');
        at += 1;
    }
    if at < rows.len() {
        let _ = writeln!(
            out,
            "\nThere is more, {} rows in all. Go on with {param}: {}.",
            rows.len(),
            at + 1
        );
    }
    Ok(out)
}

const NOT_CHANGED: &str =
    "The pull request does not change this file. Use a path from read_pr, or read_file.";

fn read_diff(db: &Db, a: &DiffArgs) -> Out {
    let id = find_pr(db, &a.pr)?;
    let c = review::changed(db, &id).map_err(why)?;
    let f = c
        .files
        .iter()
        .find(|f| f.path == a.path)
        .ok_or(NOT_CHANGED)?;
    let head = format!("Head commit: {}\n{}", c.head, file_row(f));
    if f.submodule || f.binary {
        return Ok(format!("{head}There is no text to show."));
    }
    let diff = git::text_diff(
        &c.clone,
        f.old_blob.as_deref(),
        f.new_blob.as_deref(),
        false,
    )
    .map_err(|e| why(e.into()))?;
    let rows = match diff {
        TextDiff::Text { old, new, changes } => diff_rows(&old, &new, &changes),
        TextDiff::Binary => return Ok(format!("{head}There is no text to show.")),
        TextDiff::TooLarge => return Ok(format!("{head}The file is too large to show.")),
    };
    if rows.is_empty() {
        return Ok(format!("{head}Its content is unchanged."));
    }
    Ok(format!(
        "{head}Columns: old line, new line, then - for removed and + for added.\n\n{}",
        page(&rows, a.from_row, "from_row")?
    ))
}

fn read_file(db: &Db, a: &FileArgs) -> Out {
    let id = find_pr(db, &a.pr)?;
    // Fetches the version read_pr speaks of when it is not here yet.
    review::changed(db, &id).map_err(why)?;
    let text = match review::repo_file_with(db, &id, &a.path).map_err(|e| match e {
        ReviewError::Invalid => {
            "There is no such file in this version. search_code finds paths too.".into()
        }
        e => why(e),
    })? {
        RepoFile::Text(t) => t,
        RepoFile::Binary => return Ok("This file is not text.".into()),
        RepoFile::TooLarge => return Ok("This file is too large to show.".into()),
    };
    let rows: Vec<String> = text
        .lines()
        .enumerate()
        .map(|(i, l)| format!("{:>6} {}", i + 1, short(l, LONGEST)))
        .collect();
    if rows.is_empty() {
        return Ok("The file is empty.".into());
    }
    page(&rows, a.from_line, "from_line")
}

fn search_code(db: &Db, a: &SearchArgs) -> Out {
    let id = find_pr(db, &a.pr)?;
    review::changed(db, &id).map_err(why)?;
    let f = review::find_in_repo_with(db, &id, &a.text, a.whole_word).map_err(|e| match e {
        ReviewError::Invalid => "Search for 2 to 200 characters of one line.".into(),
        e => why(e),
    })?;
    let mut rows: Vec<String> = f
        .hits
        .iter()
        .map(|h| {
            let mark = if h.defines { " (definition?)" } else { "" };
            format!("{}:{}{mark}: {}", h.path, h.line, h.text.trim())
        })
        .collect();
    rows.extend(f.files.iter().map(|p| format!("{p} (file name)")));
    if rows.is_empty() {
        return Ok("Nothing found.".into());
    }
    if f.more {
        rows.push("There is more than this. Search for something longer.".into());
    }
    Ok(rows.join("\n"))
}

/// `body` with `code` as a change GitHub can apply. The fence is longer than
/// any in the code.
fn with_suggestion(body: &str, code: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for ch in code.chars() {
        run = if ch == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let fence = "`".repeat(3.max(longest + 1));
    let code = code.strip_suffix('\n').unwrap_or(code);
    let code = if code.is_empty() {
        String::new()
    } else {
        format!("{code}\n")
    };
    format!("{}\n\n{fence}suggestion\n{code}{fence}", body.trim_end())
}

fn stage_comment(db: &Db, a: &StageArgs, client: &str) -> Out {
    let id = find_pr(db, &a.pr)?;
    if a.body.trim().is_empty() {
        return Err("The comment is empty.".into());
    }
    let old = a.side == Some(Side::Old);
    let anchor = match (a.line, a.start_line) {
        (Some(line), start) => Anchor::Lines {
            start: LineSpot {
                old,
                line: start.unwrap_or(line),
            },
            end: LineSpot { old, line },
        },
        (None, Some(_)) => return Err("Give line too: the last line it is about.".into()),
        (None, None) => Anchor::File,
    };
    let body = match &a.suggestion {
        None => a.body.clone(),
        Some(_) if old || a.line.is_none() => {
            return Err("A suggestion needs line numbers of the new version.".into());
        }
        Some(code) => with_suggestion(&a.body, code),
    };
    if body.chars().count() > store::MAX_BODY {
        return Err("The comment is too long.".into());
    }
    let c = review::changed(db, &id).map_err(why)?;
    let head = a.head.trim().to_ascii_lowercase();
    if head.len() < 7 || !c.head.starts_with(&head) {
        return Err(format!(
            "The pull request is at {} now, not at the commit you read. Read the file again.",
            c.head
        ));
    }
    let f = c
        .files
        .iter()
        .find(|f| f.path == a.path)
        .ok_or(NOT_CHANGED)?;
    let staged = db.read(|c| store::staged_ids(c, &id)).map_err(no_data)?;
    if staged.len() >= MOST_STAGED {
        return Err(format!(
            "{MOST_STAGED} comments wait for the user's check already. Remove the least useful ones first, or stop here."
        ));
    }
    let input = DraftInput {
        path: f.path.clone(),
        old_blob: f.old_blob.clone(),
        new_blob: f.new_blob.clone(),
        anchor,
        body,
        reply_to: None,
        private: false,
    };
    let d = draft::keep_draft(db, &id, &input, Some(client)).map_err(|e| match e {
        ReviewError::Invalid => "GitHub takes no comment on these lines. Use lines that read_diff shows, all from one block, or leave the lines out to comment on the file.".into(),
        e => why(e),
    })?;
    Ok(format!(
        "Staged as {} on {} ({}). The user will check it in Octoloco.",
        d.id,
        d.path,
        place(&d.anchor)
    ))
}

fn list_staged(db: &Db, a: &PrArgs) -> Out {
    let id = find_pr(db, &a.pr)?;
    let rows = db.read(|c| store::drafts(c, &id)).map_err(no_data)?;
    let mut out = String::new();
    for d in &rows {
        // The user's own comments and notes are not the assistant's business.
        let Some(by) = &d.staged_by else { continue };
        let anchor: Anchor = serde_json::from_str(&d.anchor).map_err(no_data)?;
        let _ = writeln!(out, "{}: {} ({}), by {by}", d.id, d.path, place(&anchor));
        out.push_str(&quoted(&d.body));
    }
    if out.is_empty() {
        return Ok("Nothing is waiting for the user's check.".into());
    }
    Ok(out)
}

fn remove_staged(db: &Db, a: &RemoveArgs) -> Out {
    let id = find_pr(db, &a.pr)?;
    if db
        .write(|c| store::unstage(c, &id, a.id))
        .map_err(no_data)?
    {
        Ok("Removed.".into())
    } else {
        Err("There is no such staged comment. The user may have checked or deleted it.".into())
    }
}

#[cfg(test)]
#[path = "tools_tests.rs"]
mod tools_tests;
