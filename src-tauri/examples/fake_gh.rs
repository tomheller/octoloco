//! A stand-in for `gh` used by the Rust tests, so they run the same on every
//! platform instead of relying on a `#!/bin/sh` script. A test copies this
//! program to `<dir>/gh` (see `crate::testutil`) and describes what it should
//! do with files in `<dir>`; the program finds that directory from its own
//! location. It never touches the network.
//!
//! Files in `<dir>` (all optional):
//! - `style`: `oneline` logs `gh <args>` per call and answers from the reply
//!   files below; anything else logs one argument per line then `--END--`
//!   and prints `out.json` or `out.txt` (and `err.txt` on stderr).
//! - `calls.log`: appended to on every call.
//! - `env-vars`: names, one per line; each call overwrites `env.log` with
//!   their values in that order, `<unset>` for a missing one.
//! - `stdin`: when present, what arrives on stdin is appended to `stdin.log`,
//!   one line per call.
//! - `code`: the exit status to finish with.
//! - `r_<key>`: the reply to a call whose fourth argument, with every
//!   non-alphanumeric character turned into `_`, is `<key>`; `p_<key>` is the
//!   same for any call whose key starts with `<key>` (the longest wins);
//!   `default.txt` answers the rest, then `[]`.

use std::io::Write;
use std::path::Path;

/// The directory this fake lives in: the first PATH entry holding a `fake-gh`
/// marker (tests link the program rather than copy it on Unix, which would
/// hide its real location), else the directory of the program itself.
fn home_dir() -> Option<std::path::PathBuf> {
    let from_path = std::env::var_os("PATH")
        .and_then(|p| std::env::split_paths(&p).find(|d| d.join("fake-gh").exists()));
    from_path.or_else(|| {
        std::env::current_exe()
            .ok()?
            .parent()
            .map(Path::to_path_buf)
    })
}

fn read(dir: &Path, name: &str) -> Option<String> {
    std::fs::read_to_string(dir.join(name)).ok()
}

fn append(dir: &Path, text: &str) {
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("calls.log"))
    {
        let _ = f.write_all(text.as_bytes());
    }
}

fn reply(dir: &Path, args: &[String]) -> String {
    let key: String = args
        .get(3)
        .map(|a| {
            a.chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect()
        })
        .unwrap_or_default();
    if let Some(body) = read(dir, &format!("r_{key}")) {
        return body;
    }
    let mut best: Option<(usize, String)> = None;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Some(prefix) = name.strip_prefix("p_") else {
                continue;
            };
            let longer = best.as_ref().is_none_or(|(n, _)| prefix.len() > *n);
            let body = read(dir, &name);
            if let (true, true, Some(body)) = (key.starts_with(prefix), longer, body) {
                best = Some((prefix.len(), body));
            }
        }
    }
    if let Some((_, body)) = best {
        return body;
    }
    read(dir, "default.txt").unwrap_or_else(|| "[]\n".to_string())
}

fn main() {
    let Some(dir) = home_dir() else {
        std::process::exit(99);
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let oneline = read(&dir, "style").is_some_and(|s| s.trim() == "oneline");

    if oneline {
        append(
            &dir,
            &format!(
                "gh{}\n",
                args.iter().map(|a| format!(" {a}")).collect::<String>()
            ),
        );
    } else {
        append(
            &dir,
            &format!(
                "{}--END--\n",
                args.iter().map(|a| format!("{a}\n")).collect::<String>()
            ),
        );
    }
    if let Some(names) = read(&dir, "env-vars") {
        let seen: String = names
            .lines()
            .map(|n| {
                format!(
                    "{}\n",
                    std::env::var(n).unwrap_or_else(|_| "<unset>".into())
                )
            })
            .collect();
        let _ = std::fs::write(dir.join("env.log"), seen);
    }
    if dir.join("stdin").exists() {
        let mut text = String::new();
        let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut text);
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("stdin.log"))
        {
            let _ = f.write_all(format!("{text}\n").as_bytes());
        }
    }
    let mut out = std::io::stdout();
    if oneline {
        let _ = out.write_all(reply(&dir, &args).as_bytes());
    } else {
        let _ = out.write_all(
            read(&dir, "out.json")
                .or_else(|| read(&dir, "out.txt"))
                .unwrap_or_default()
                .as_bytes(),
        );
        let _ = std::io::stderr().write_all(read(&dir, "err.txt").unwrap_or_default().as_bytes());
    }
    let _ = out.flush();
    let code = read(&dir, "code")
        .and_then(|c| c.trim().parse::<i32>().ok())
        .unwrap_or(0);
    std::process::exit(code);
}
