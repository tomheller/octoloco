//! Clone-root scan (W3): finds git clones under the configured clone roots,
//! reads `git remote -v`, matches github.com remotes to `repo.full_name`,
//! and records the clone in `repo.local_path`.
//!
//! A root is scanned two levels deep (`root/<repo>` and `root/<org>/<repo>`);
//! a directory that is a clone is not descended into. Non-git directories,
//! unreadable directories, failing `git` calls and remotes that are not
//! github.com URLs are skipped, never errors. `git` is spawned with an
//! argument array, without a shell, and with the variables that would
//! redirect it to another repository removed.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use rusqlite::{Connection, params};

use crate::db::DbResult;

/// How deep below a root a clone may sit.
pub const MAX_DEPTH: usize = 2;

/// Variables that would make git read a repository other than `-C`'s.
const SCRUBBED_ENV: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_NAMESPACE",
    "GIT_CEILING_DIRECTORIES",
];

/// The result of one scan.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanReport {
    /// Clones found (directories with a `.git`).
    pub clones: usize,
    /// `owner/name` (lower case) -> clone paths whose remotes name it, sorted.
    pub found: BTreeMap<String, Vec<PathBuf>>,
    /// Like `found`, but for remotes on a host that is not recognisably
    /// GitHub (an SSH key alias such as `work-key`). Only used for repos the
    /// app lists.
    pub loose: BTreeMap<String, Vec<PathBuf>>,
    /// `repo` rows whose `local_path` changed.
    pub updated: usize,
    /// Clones whose remotes git could not be asked for.
    pub unreadable: usize,
    /// The first reason git gave for one of them (its first line).
    pub first_error: Option<String>,
    /// Up to [`SKIPPED_EXAMPLES`] folder names in a code root that were not
    /// entered because they are not an enabled org's folder.
    pub skipped_dirs: Vec<String>,
    /// Up to [`EXAMPLES`] remotes that are not github.com ones, without credentials.
    pub other_remotes: Vec<String>,
}

impl ScanReport {
    /// `found` plus the `loose` names that no GitHub remote named: what is
    /// matched against the app's repos.
    pub fn candidates(&self) -> BTreeMap<String, Vec<PathBuf>> {
        let mut all = self.found.clone();
        for (k, v) in &self.loose {
            all.entry(k.clone()).or_insert_with(|| v.clone());
        }
        all
    }
}

/// How many skipped folder names a report carries.
pub const SKIPPED_EXAMPLES: usize = 12;

/// How many example remotes a report carries.
pub const EXAMPLES: usize = 3;

/// A remote URL for display: the account part (which may hold a token) is
/// dropped, and the text is cut short.
pub fn redact_url(url: &str) -> String {
    let shown = if let Some((scheme, rest)) = url.split_once("://") {
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
        format!("{scheme}://{host}/{path}")
    } else if let Some((userhost, path)) = url.split_once(':') {
        let host = userhost.rsplit_once('@').map_or(userhost, |(_, h)| h);
        format!("{host}:{path}")
    } else {
        url.to_string()
    };
    shown.chars().take(80).collect()
}

/// True for github.com, its SSH-over-443 host, and the host aliases people
/// put in `~/.ssh/config` to pick a key per account (`github-work`,
/// `github_work`, `github.com-work`). A match is only used when `owner/name`
/// is a repo the app already lists, so a loose host rule cannot invent one.
fn github_host(host: &str) -> bool {
    let h = host.to_ascii_lowercase();
    h == "github.com"
        || h == "ssh.github.com"
        || h.starts_with("github.com-")
        || h.starts_with("github-")
        || h.starts_with("github_")
}

/// Extracts `owner/name` from a github.com remote URL in any of the forms
/// git accepts: `https://github.com/o/r(.git)`, `git@github.com:o/r.git`,
/// `ssh://git@github.com[:22]/o/r.git`, `git://github.com/o/r.git`. The
/// host is compared case-insensitively; the result is lower case. Anything
/// else (another host, a local path, extra path segments) is `None`.
pub fn parse_remote_url(url: &str) -> Option<String> {
    parse_remote(url, false)
}

/// [`parse_remote_url`] without the host check: `owner/name` from any
/// `https`/`http`/`ssh`/`git` URL or `[user@]host:owner/name`, whatever the
/// host is called. Only meaningful for a repo the app already lists (an SSH
/// alias like `work-key` gives no sign of GitHub). Local paths, `file://`
/// URLs and one-letter hosts (`C:\...`) are still `None`.
pub fn parse_remote_url_any_host(url: &str) -> Option<String> {
    parse_remote(url, true)
}

fn parse_remote(url: &str, any_host: bool) -> Option<String> {
    let host_ok = |h: &str| {
        if any_host {
            h.chars().count() > 1 && !h.contains(['\\', '/'])
        } else {
            github_host(h)
        }
    };
    let rest = if !url.contains("://") {
        // scp-like `[user@]host:path`; the user may be anything, even an
        // email address with its own `@`, so the host follows the last one.
        let (userhost, path) = url.split_once(':')?;
        if userhost.contains('/') {
            return None;
        }
        let host = userhost.rsplit_once('@').map_or(userhost, |(_, h)| h);
        host_ok(host).then_some(path)?
    } else {
        let (scheme, r) = url.split_once("://")?;
        if !["https", "http", "ssh", "git"].contains(&scheme.to_ascii_lowercase().as_str()) {
            return None;
        }
        let (authority, path) = r.split_once('/')?;
        let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
        let host = host.split_once(':').map_or(host, |(h, _)| h);
        host_ok(host).then_some(path)?
    };
    let rest = rest.strip_prefix('/').unwrap_or(rest);
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    let rest = rest.strip_suffix(".git").unwrap_or(rest);
    let (owner, name) = rest.split_once('/')?;
    let ok = |s: &str| {
        !s.is_empty()
            && s != "."
            && s != ".."
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    (ok(owner) && ok(name)).then(|| format!("{owner}/{name}").to_ascii_lowercase())
}

/// Every distinct `owner/name` named by `git remote -v` output. Lines that
/// do not parse are skipped.
pub fn parse_remote_v(output: &str) -> Vec<String> {
    parse_remote_lines(output, parse_remote_url)
}

/// [`parse_remote_v`] for any host (see [`parse_remote_url_any_host`]).
pub fn parse_remote_v_any_host(output: &str) -> Vec<String> {
    parse_remote_lines(output, parse_remote_url_any_host)
}

fn parse_remote_lines(output: &str, parse: fn(&str) -> Option<String>) -> Vec<String> {
    let mut out: Vec<String> = output
        .lines()
        .filter_map(|l| {
            let mut parts = l.split_whitespace();
            let _name = parts.next()?;
            parse(parts.next()?)
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// What the remotes of `dir` point at, as `name url` lines: `git remote -v`
/// (after the user's `url.<base>.insteadOf` rewrites) followed by the URLs as
/// written in the repository's config (before any rewrite). A rewrite that
/// swaps `github.com` for an SSH host alias hides the repo from the first
/// list, not from the second. `Err` with git's first message line when both fail.
fn remote_v(dir: &Path, extra_env: &[(OsString, OsString)]) -> Result<String, String> {
    let shown = git_out(dir, &["remote", "-v"], extra_env);
    let raw = git_out(
        dir,
        &["config", "--get-regexp", r"^remote\..*\.(push)?url$"],
        extra_env,
    );
    match (shown, raw) {
        // `config --get-regexp` fails (exit 1) when there is no remote at all.
        (Err(why), Err(_)) => Err(why),
        (a, b) => Ok(format!(
            "{}\n{}",
            a.unwrap_or_default(),
            b.unwrap_or_default()
        )),
    }
}

/// `git -C dir <args>` stdout, or `None` if git fails or prints non-UTF-8.
fn git_out(
    dir: &Path,
    args: &[&str],
    extra_env: &[(OsString, OsString)],
) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(dir).args(args);
    for k in SCRUBBED_ENV {
        cmd.env_remove(k);
    }
    cmd.env("GIT_TERMINAL_PROMPT", "0");
    cmd.envs(crate::platform::tool_path().map(|p| ("PATH", p)));
    cmd.envs(extra_env.iter().map(|(k, v)| (k, v)));
    crate::platform::hide_window(&mut cmd);
    let out = cmd
        .output()
        .map_err(|e| format!("git did not start: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let line = err.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
        return Err(line.trim().chars().take(160).collect());
    }
    String::from_utf8(out.stdout).map_err(|_| "git printed text that is not UTF-8".to_string())
}

fn is_clone(dir: &Path) -> bool {
    dir.join(".git").symlink_metadata().is_ok()
}

/// Clone directories under `root`, at most [`MAX_DEPTH`] levels down, in
/// sorted order. Symlinked directories are not followed.
fn find_clones(root: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if is_clone(root) {
        out.push(root.to_path_buf());
        return;
    }
    if depth == MAX_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    dirs.sort();
    for d in dirs {
        find_clones(&d, depth + 1, out);
    }
}

/// Clones in a code root, looking only where the app's layout puts them:
/// directly in `root` (`root/<repo>`) and in `root/<org>` for the given orgs
/// (`root/<org>/<repo>`). Every other folder is left alone, so a large
/// projects folder is not walked.
fn find_org_clones(
    root: &Path,
    orgs: &[String],
    out: &mut Vec<PathBuf>,
    skipped: &mut Vec<String>,
) {
    // The code root is a folder of clones even if it has a `.git` of its own
    // (a stray one, or a repo that holds the projects): never stop at it.
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    dirs.sort();
    for d in dirs {
        let is_org = d
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| orgs.iter().any(|o| o.eq_ignore_ascii_case(n)));
        if is_clone(&d) {
            out.push(d);
        } else if is_org {
            find_clones(&d, 1, out);
        } else if skipped.len() < SKIPPED_EXAMPLES {
            skipped.extend(d.file_name().and_then(|n| n.to_str()).map(str::to_string));
        }
    }
}

/// Scans `roots` and maps each github.com `owner/name` to its clones.
pub fn scan_roots(roots: &[PathBuf], extra_env: &[(OsString, OsString)]) -> ScanReport {
    scan_paths(roots, &[], &[], extra_env)
}

/// [`scan_roots`] for `roots` (looked through two levels deep) plus
/// `org_roots`, which are only searched in their `<org>` folders for `orgs`
/// and for clones directly inside them.
pub fn scan_paths(
    roots: &[PathBuf],
    org_roots: &[PathBuf],
    orgs: &[String],
    extra_env: &[(OsString, OsString)],
) -> ScanReport {
    let mut clones = Vec::new();
    let mut skipped = Vec::new();
    for (root, by_org) in roots
        .iter()
        .map(|r| (r, false))
        .chain(org_roots.iter().map(|r| (r, true)))
    {
        // Without Windows' `\\?\` prefix: git often refuses a `-C` path in that form.
        let Ok(root) = root.canonicalize().map(crate::platform::plain_path) else {
            continue;
        };
        if !root.is_dir() {
            continue;
        }
        if by_org {
            find_org_clones(&root, orgs, &mut clones, &mut skipped);
        } else {
            find_clones(&root, 0, &mut clones);
        }
    }
    clones.sort();
    clones.dedup();
    let mut report = ScanReport {
        clones: clones.len(),
        skipped_dirs: skipped,
        ..ScanReport::default()
    };
    for clone in clones {
        let out = match remote_v(&clone, extra_env) {
            Ok(out) => out,
            Err(why) => {
                report.unreadable += 1;
                report
                    .first_error
                    .get_or_insert_with(|| format!("{}: {why}", clone.display()));
                continue;
            }
        };
        let names = parse_remote_v(&out);
        if names.is_empty() && report.other_remotes.len() < EXAMPLES {
            let url = out
                .lines()
                .filter_map(|l| l.split_whitespace().nth(1))
                .next();
            if let Some(u) = url {
                report.other_remotes.push(redact_url(u));
            }
        }
        for full_name in parse_remote_v_any_host(&out) {
            if !names.contains(&full_name) {
                report
                    .loose
                    .entry(full_name)
                    .or_default()
                    .push(clone.clone());
            }
        }
        for full_name in names {
            report
                .found
                .entry(full_name)
                .or_default()
                .push(clone.clone());
        }
    }
    report
}

/// The configured clone roots, in id order.
pub fn clone_roots(conn: &Connection) -> DbResult<Vec<PathBuf>> {
    let mut st = conn.prepare("SELECT path FROM clone_root ORDER BY id")?;
    let rows = st.query_map([], |r| r.get::<_, String>(0))?;
    Ok(rows
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(PathBuf::from)
        .collect())
}

/// Sets `repo.local_path` for every repo whose `full_name` (any case) was
/// found. A repo whose current `local_path` is among its found clones keeps
/// it; otherwise the first clone in path order is recorded. Repos that were
/// not found are left alone. One transaction; returns rows changed.
pub fn apply_matches(conn: &Connection, found: &BTreeMap<String, Vec<PathBuf>>) -> DbResult<usize> {
    let tx = conn.unchecked_transaction()?;
    let mut updated = 0;
    {
        let mut select =
            tx.prepare("SELECT id, local_path FROM repo WHERE lower(full_name) = ?1")?;
        let mut update = tx.prepare("UPDATE repo SET local_path = ?2 WHERE id = ?1")?;
        for (full_name, paths) in found {
            let rows: Vec<(i64, Option<String>)> = select
                .query_map([full_name], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<_, _>>()?;
            let paths: Vec<String> = paths
                .iter()
                .filter_map(|p| p.to_str().map(str::to_string))
                .collect();
            let Some(first) = paths.first() else { continue };
            for (id, current) in rows {
                if current.as_ref().is_some_and(|c| paths.contains(c)) {
                    continue;
                }
                updated += update.execute(params![id, first])?;
            }
        }
    }
    tx.commit()?;
    Ok(updated)
}

/// Reads the clone roots from the database, scans them and records
/// matches in `repo.local_path`.
pub fn scan_clone_roots(conn: &Connection) -> DbResult<ScanReport> {
    scan_clone_roots_env(conn, &[])
}

/// Clears `repo.local_path` where the folder is gone (deleted or moved
/// away), so a repo is not shown as cloned when it is not. Returns how many
/// rows were cleared. A folder that comes back is found again by the next
/// scan.
pub fn forget_missing(conn: &Connection) -> DbResult<usize> {
    let rows: Vec<(i64, String)> = conn
        .prepare(
            "SELECT id, local_path FROM repo WHERE local_path IS NOT NULL AND local_path <> ''",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut cleared = 0;
    for (id, path) in rows {
        if !Path::new(&path).join(".git").exists() {
            cleared += conn.execute("UPDATE repo SET local_path = NULL WHERE id = ?1", [id])?;
        }
    }
    Ok(cleared)
}

/// [`scan_clone_roots`] with extra variables for every `git` child.
pub fn scan_clone_roots_env(
    conn: &Connection,
    extra_env: &[(OsString, OsString)],
) -> DbResult<ScanReport> {
    scan_clone_roots_with(conn, &[], &[], extra_env)
}

/// [`scan_clone_roots_env`] that also scans `code_roots` (the folder the app
/// clones into), but only in the folders of `orgs` (the enabled ones) and
/// directly inside it, then forgets clones whose folder is gone.
pub fn scan_clone_roots_with(
    conn: &Connection,
    code_roots: &[PathBuf],
    orgs: &[String],
    extra_env: &[(OsString, OsString)],
) -> DbResult<ScanReport> {
    let roots = clone_roots(conn)?;
    let code_roots: Vec<PathBuf> = code_roots
        .iter()
        .filter(|r| !roots.contains(r))
        .cloned()
        .collect();
    let mut report = scan_paths(&roots, &code_roots, orgs, extra_env);
    report.updated = apply_matches(conn, &report.candidates())? + forget_missing(conn)?;
    Ok(report)
}

#[cfg(test)]
#[path = "clone_scan_tests.rs"]
mod clone_scan_tests;
