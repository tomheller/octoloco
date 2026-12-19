//! Differences between the desktop platforms, as small pure functions so they
//! can be tested on any machine.
//!
//! * macOS apps started from Finder get a bare PATH (`/usr/bin:/bin:...`), so
//!   Homebrew's `gh` and `git` are not found; [`tool_path`] adds the usual
//!   install directories. Nothing mutates the process environment (clippy
//!   forbids it); callers pass the value to each child they start.
//! * Windows has no `HOME`; [`home_dir`] falls back to `USERPROFILE`.
//! * Windows `canonicalize` returns `\\?\C:\...`, which many editors and
//!   terminals reject; [`plain_path`] drops that prefix when it is harmless.
//! * Editor and terminal commands are one line of text; [`split_command`]
//!   honours quotes so a program path may contain spaces.

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

/// Directories where `gh`, `git` and common editors live on macOS but that a
/// Finder-launched app does not have on its PATH.
const MAC_TOOL_DIRS: [&str; 3] = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"];

/// The user's home directory: `HOME`, else `USERPROFILE` (Windows).
pub fn home_dir() -> Option<PathBuf> {
    home_from(std::env::var_os("HOME"), std::env::var_os("USERPROFILE"))
}

fn home_from(home: Option<OsString>, profile: Option<OsString>) -> Option<PathBuf> {
    [home, profile]
        .into_iter()
        .flatten()
        .find(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// `path` with `extra` directories appended when they are missing, keeping the
/// original order first. An unset or empty PATH becomes just the extras.
pub fn with_dirs(path: Option<&OsStr>, extra: &[PathBuf]) -> OsString {
    let mut dirs: Vec<PathBuf> = path
        .map(|p| std::env::split_paths(p).collect())
        .unwrap_or_default();
    dirs.retain(|d| !d.as_os_str().is_empty());
    for e in extra {
        if !dirs.contains(e) {
            dirs.push(e.clone());
        }
    }
    std::env::join_paths(dirs).unwrap_or_else(|_| path.map(OsStr::to_os_string).unwrap_or_default())
}

/// The PATH for child processes on macOS (see the module docs); `None` on
/// every other platform, where the inherited PATH is already right.
pub fn tool_path() -> Option<OsString> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let mut extra: Vec<PathBuf> = MAC_TOOL_DIRS.iter().map(PathBuf::from).collect();
    if let Some(home) = home_dir() {
        extra.push(home.join(".local/bin"));
    }
    Some(with_dirs(std::env::var_os("PATH").as_deref(), &extra))
}

/// The process environment, with [`tool_path`] applied when there is one.
pub fn child_parent_env() -> std::collections::HashMap<OsString, OsString> {
    let mut env: std::collections::HashMap<OsString, OsString> = std::env::vars_os().collect();
    if let Some(p) = tool_path() {
        env.insert(OsString::from("PATH"), p);
    }
    env
}

/// Drops Windows' `\\?\` verbatim prefix from a path that has a plain
/// equivalent (`\\?\C:\x` becomes `C:\x`; `\\?\UNC\h\s` becomes `\\h\s`).
/// Anything else, and every Unix path, is returned unchanged.
pub fn plain_path(p: PathBuf) -> PathBuf {
    let Some(s) = p.to_str() else { return p };
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        let b = rest.as_bytes();
        if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
            return PathBuf::from(rest);
        }
    }
    p
}

/// Splits a command line on whitespace; `"double"` or `'single'` quotes group
/// words that contain spaces and are removed. A backslash is literal, so
/// Windows paths survive. An unclosed quote runs to the end of the text.
pub fn split_command(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut started = false;
    let mut quote: Option<char> = None;
    for c in text.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => cur.push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                started = true;
            }
            None if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut cur));
                    started = false;
                }
            }
            None => {
                cur.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(cur);
    }
    words
}

/// What follows a leading `~/` or `~\` in `root`, if it starts that way.
pub fn tilde_rest(root: &str) -> Option<&str> {
    root.strip_prefix("~/").or_else(|| root.strip_prefix("~\\"))
}

#[cfg(test)]
#[path = "platform_tests.rs"]
mod platform_tests;
