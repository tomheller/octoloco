//! Structured logging (N3): one JSON line per event, appended to
//! `octoloco.log` in the app log directory, initialised from the startup
//! path in `lib.rs`.
//!
//! Every formatted line passes through [`RedactingWriter`] before it reaches
//! the file, so redaction lives in this one place ([`redact`]):
//!
//! * GitHub tokens (`ghp_`, `gho_`, `ghs_`, `ghu_`, `ghr_`, `github_pat_`)
//!   wherever they start, even right after a word character or in a URL;
//! * the credential after an auth scheme word (`Bearer`, `Basic`, `token`),
//!   so unprefixed and base64 values go too;
//! * the value after any secret-looking name in either case (`GH_TOKEN=`,
//!   `gh_token=`, `"access_token":"..."`, `("GITHUB_TOKEN", "...")` as an
//!   environment dump prints it);
//! * the value of every secret-looking variable set in this process.
//!
//! Over-redaction is accepted: a false positive only blanks log text.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use tracing_subscriber::fmt::MakeWriter;

/// The log file's name inside the app log directory.
pub const LOG_FILE: &str = "octoloco.log";

/// What replaces every redacted value.
pub const REDACTED: &str = "[REDACTED]";

/// Every GitHub token prefix; a token is a prefix plus word characters.
pub const TOKEN_PREFIXES: [&str; 6] = ["github_pat_", "ghp_", "gho_", "ghs_", "ghu_", "ghr_"];

/// Auth scheme words whose following value is a credential.
const AUTH_SCHEMES: [&str; 3] = ["bearer", "basic", "token"];

/// Name parts (any case) that mark a secret-holding name.
const SECRET_WORDS: [&str; 10] = [
    "token",
    "secret",
    "password",
    "passwd",
    "credential",
    "authorization",
    "api_key",
    "apikey",
    "private_key",
    "access_key",
];

/// True for a variable or field name, in any case, that may hold a secret.
fn is_secret_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with("gh_") || n.starts_with("github_") || SECRET_WORDS.iter().any(|w| n.contains(w))
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// True when a word may start at `i`: at the start, after a non-word
/// byte, or right after a JSON escape such as `\n` (JSON-escaped text).
fn starts_word(b: &[u8], i: usize) -> bool {
    i == 0
        || !is_word(b[i - 1])
        || (i >= 2 && b[i - 2] == b'\\' && matches!(b[i - 1], b'n' | b't' | b'r'))
}

fn is_value_end(b: u8) -> bool {
    matches!(b, b'"' | b'\\' | b',' | b')' | b']' | b'}' | b';' | b'&') || b.is_ascii_whitespace()
}

/// Replaces GitHub tokens with [`REDACTED`].
fn redact_tokens(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let (mut i, mut from) = (0, 0);
    while i < b.len() {
        // Anywhere, even after a word character (`token_ghp_...`).
        let prefix = TOKEN_PREFIXES
            .iter()
            .find(|p| b[i..].starts_with(p.as_bytes()));
        if let Some(p) = prefix {
            let mut j = i + p.len();
            while j < b.len() && is_word(b[j]) {
                j += 1;
            }
            if j > i + p.len() {
                out.push_str(&s[from..i]);
                out.push_str(REDACTED);
                (i, from) = (j, j);
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&s[from..]);
    out
}

/// True for a byte of a credential value: base64, base64url, hex, or the
/// `.~` of opaque tokens.
fn is_credential_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'-' | b'_' | b'.' | b'~')
}

/// Replaces the credential after an auth scheme word (`Bearer x`,
/// `Basic x`, `token x`, any case) with [`REDACTED`].
fn redact_schemes(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let (mut i, mut from) = (0, 0);
    while i < b.len() {
        let scheme = starts_word(b, i)
            .then(|| {
                AUTH_SCHEMES.iter().find(|w| {
                    b.len() >= i + w.len() && b[i..i + w.len()].eq_ignore_ascii_case(w.as_bytes())
                })
            })
            .flatten();
        let Some(w) = scheme else {
            i += 1;
            continue;
        };
        let mut k = i + w.len();
        if k >= b.len() || b[k] != b' ' {
            i += 1;
            continue;
        }
        while k < b.len() && b[k] == b' ' {
            k += 1;
        }
        let start = k;
        // A credential starts alphanumeric; `token = v` is left to the
        // name pass, which redacts `v`.
        if k >= b.len() || !b[k].is_ascii_alphanumeric() {
            i += 1;
            continue;
        }
        while k < b.len() && is_credential_byte(b[k]) {
            k += 1;
        }
        if k > start {
            out.push_str(&s[from..start]);
            out.push_str(REDACTED);
            from = k;
        }
        i = k.max(i + 1);
    }
    out.push_str(&s[from..]);
    out
}

/// Replaces the value after a secret-looking name (`NAME=v`, `NAME: v`,
/// `"NAME", "v"`, JSON-escaped or not) with [`REDACTED`].
fn redact_named(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let (mut i, mut from) = (0, 0);
    while i < b.len() {
        let escape_letter = i > 0 && b[i - 1] == b'\\' && matches!(b[i], b'n' | b't' | b'r');
        if escape_letter || !is_word(b[i]) || !starts_word(b, i) {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < b.len() && is_word(b[j]) {
            j += 1;
        }
        if !is_secret_name(&s[i..j]) {
            i = j;
            continue;
        }
        // Skip the closing quote, separator and opening quote.
        let mut k = j;
        // Quotes only: a backslash counts only as the start of `\"`, so an
        // escape such as `\n` after an empty value is never split.
        let skip_quotes = |k: &mut usize| {
            loop {
                match b.get(*k) {
                    Some(b'"' | b'\'') => *k += 1,
                    Some(b'\\') if b.get(*k + 1) == Some(&b'"') => *k += 2,
                    _ => break,
                }
            }
        };
        skip_quotes(&mut k);
        while k < b.len() && b[k] == b' ' {
            k += 1;
        }
        if k >= b.len() || !matches!(b[k], b'=' | b':' | b',') {
            i = j;
            continue;
        }
        k += 1;
        while k < b.len() && b[k] == b' ' {
            k += 1;
        }
        skip_quotes(&mut k);
        let start = k;
        while k < b.len() && !is_value_end(b[k]) {
            k += 1;
        }
        if k > start {
            out.push_str(&s[from..start]);
            out.push_str(REDACTED);
            from = k;
        }
        i = k.max(j);
    }
    out.push_str(&s[from..]);
    out
}

/// Every secret-looking variable's value in this process's environment
/// (values shorter than 4 bytes are skipped to keep lines readable).
fn env_secrets() -> Vec<String> {
    let mut v: Vec<String> = std::env::vars_os()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
        .filter(|(k, v)| is_secret_name(k) && v.len() >= 4)
        .map(|(_, v)| v)
        .collect();
    v.sort_by_key(|s| std::cmp::Reverse(s.len()));
    v
}

/// The one redaction every log line passes through.
pub fn redact(line: &str) -> String {
    let mut s = redact_named(&redact_schemes(&redact_tokens(line)));
    for secret in env_secrets() {
        if s.contains(&secret) {
            s = s.replace(&secret, REDACTED);
        }
    }
    s
}

/// Hands out a [`RedactingWriter`] per event over one shared file.
#[derive(Clone)]
pub struct RedactingMakeWriter {
    file: Arc<Mutex<File>>,
}

/// Buffers one formatted event and writes it, redacted, on drop.
pub struct RedactingWriter {
    file: Arc<Mutex<File>>,
    buf: Vec<u8>,
}

impl Write for RedactingWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.buf.extend_from_slice(data);
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        if self.buf.is_empty() {
            return Ok(());
        }
        let text = redact(&String::from_utf8_lossy(&self.buf));
        self.buf.clear();
        let mut f = self.file.lock().unwrap_or_else(|p| p.into_inner());
        f.write_all(text.as_bytes())?;
        f.flush()
    }
}

impl Drop for RedactingWriter {
    fn drop(&mut self) {
        let _ = self.flush();
    }
}

impl<'a> MakeWriter<'a> for RedactingMakeWriter {
    type Writer = RedactingWriter;
    fn make_writer(&'a self) -> Self::Writer {
        RedactingWriter {
            file: Arc::clone(&self.file),
            buf: Vec::new(),
        }
    }
}

/// Opens (creating, appending) the log file in `log_dir`.
fn open_log(log_dir: &Path) -> io::Result<(PathBuf, RedactingMakeWriter)> {
    std::fs::create_dir_all(log_dir)?;
    let path = log_dir.join(LOG_FILE);
    let file = OpenOptions::new().create(true).append(true).open(&path)?;
    Ok((
        path,
        RedactingMakeWriter {
            file: Arc::new(Mutex::new(file)),
        },
    ))
}

/// The JSON subscriber that writes redacted lines to `log_dir`'s log file.
pub fn subscriber(
    log_dir: &Path,
) -> io::Result<(PathBuf, impl tracing::Subscriber + Send + Sync + 'static)> {
    let (path, writer) = open_log(log_dir)?;
    let sub = tracing_subscriber::fmt()
        .json()
        .with_writer(writer)
        .with_ansi(false)
        .with_max_level(tracing::Level::INFO)
        .finish();
    Ok((path, sub))
}

static INSTALLED: OnceLock<PathBuf> = OnceLock::new();

/// Installs the process-wide logger writing to `log_dir` and returns the
/// log file's path. Later calls keep the first file and return its path.
pub fn init(log_dir: &Path) -> io::Result<PathBuf> {
    if let Some(p) = INSTALLED.get() {
        return Ok(p.clone());
    }
    let (path, sub) = subscriber(log_dir)?;
    tracing::subscriber::set_global_default(sub).map_err(io::Error::other)?;
    let path = INSTALLED.get_or_init(|| path).clone();
    tracing::info!(target: "octoloco", event = "logging_started");
    Ok(path)
}

#[cfg(test)]
#[path = "logging_tests.rs"]
mod logging_tests;
