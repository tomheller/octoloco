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
//! * A Windows GUI app that starts `gh` or `git` would flash a console window
//!   for each call; [`hide_window`] starts background children without one.
//!   Editor and terminal launches are not hidden: a terminal needs its window.
//! * Windows does not find `code.cmd` from the bare name `code`;
//!   [`resolve_program`] looks a program up on PATH with the PATHEXT
//!   extensions, so the saved command `code` works as it does in a shell.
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

/// Windows process creation flag: do not create a console window.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Starts `cmd` without a console window on Windows; no effect elsewhere.
pub fn hide_window(cmd: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

/// [`hide_window`] for a tokio command.
pub fn hide_window_tokio(cmd: &mut tokio::process::Command) {
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

/// Extensions tried, in order, when PATHEXT is unset.
const DEFAULT_PATHEXT: &str = ".COM;.EXE;.BAT;.CMD";

/// Finds `program` the way a Windows shell does: a name that already has an
/// extension, or a path, is used as given when it exists; a bare name is
/// tried in each PATH directory with each PATHEXT extension. `exists` is the
/// file check (a parameter so tests need no Windows). Returns `None` when
/// nothing matches.
pub fn find_program(
    program: &str,
    path: Option<&OsStr>,
    pathext: Option<&OsStr>,
    exists: &dyn Fn(&std::path::Path) -> bool,
) -> Option<PathBuf> {
    let direct = std::path::Path::new(program);
    let has_dir = program.contains('/') || program.contains('\\');
    let has_ext = direct.extension().is_some();
    let exts: Vec<String> = pathext
        .and_then(OsStr::to_str)
        .unwrap_or(DEFAULT_PATHEXT)
        .split(';')
        .filter(|e| !e.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let with_exts = |base: PathBuf| -> Option<PathBuf> {
        if has_ext && exists(&base) {
            return Some(base);
        }
        exts.iter().find_map(|e| {
            let mut name = base.clone().into_os_string();
            name.push(e);
            let p = PathBuf::from(name);
            exists(&p).then_some(p)
        })
    };
    if has_dir {
        return with_exts(direct.to_path_buf());
    }
    std::env::split_paths(path?)
        .filter(|d| !d.as_os_str().is_empty())
        .find_map(|d| with_exts(d.join(program)))
}

/// The program to start for a saved command's first word: on Windows its
/// resolved path (so `code` finds `code.cmd`), else the word unchanged.
pub fn resolve_program(program: &str) -> OsString {
    if !cfg!(windows) {
        return OsString::from(program);
    }
    let found = find_program(
        program,
        std::env::var_os("PATH").as_deref(),
        std::env::var_os("PATHEXT").as_deref(),
        &|p| p.is_file(),
    );
    found.map_or_else(|| OsString::from(program), PathBuf::into_os_string)
}

/// The folder holding the database: `OCTOLOCO_DATA_DIR` when set and not
/// empty (development runs against a seeded copy, see `pnpm dev:seed`), else
/// the platform's app data folder.
pub fn data_dir(default: PathBuf, over: Option<OsString>) -> PathBuf {
    over.filter(|v| !v.is_empty())
        .map_or(default, PathBuf::from)
}

/// Whether an on/off environment value is on: set, not empty and not "0".
pub fn flag_on(v: Option<OsString>) -> bool {
    v.is_some_and(|v| !v.is_empty() && v != "0")
}

/// What follows a leading `~/` or `~\` in `root`, if it starts that way.
pub fn tilde_rest(root: &str) -> Option<&str> {
    root.strip_prefix("~/").or_else(|| root.strip_prefix("~\\"))
}

#[cfg(test)]
#[path = "platform_tests.rs"]
mod platform_tests;
