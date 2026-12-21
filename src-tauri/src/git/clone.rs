//! `git clone` with streamed progress and cancellation (the Repos view's
//! Clone button). Like worktree creation: git's stderr lines are forwarded as
//! they arrive; a cancel flag kills git and removes the half-made folder.
//! The target must not exist when this starts, so removing it is always safe.

use std::io::Read;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use super::worktree::Git;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CloneError {
    #[error("the clone was cancelled")]
    Cancelled,
    #[error("something already exists at the clone path")]
    Exists,
    #[error("git could not be run")]
    Spawn,
    #[error("the clone path is not usable")]
    Path,
    #[error("git clone failed")]
    Failed,
    /// No credentials for GitHub, or they were refused.
    #[error("git has no usable credentials")]
    Auth,
    /// The repo does not exist or the account cannot see it.
    #[error("the repo was not found or is not accessible")]
    NotFound,
    /// GitHub could not be reached.
    #[error("GitHub could not be reached")]
    Network,
    /// The disk is full.
    #[error("no space left on the disk")]
    Disk,
}

/// Reads git's last error lines into a reason; `Failed` when none matches.
/// Order matters: a full disk and missing credentials are stated plainly by
/// git, while "unable to access" alone is only a network failure.
pub fn classify(stderr: &str) -> CloneError {
    let t = stderr.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| t.contains(n));
    if has(&["no space left"]) {
        CloneError::Disk
    } else if has(&[
        "authentication failed",
        "could not read username",
        "could not read password",
        "terminal prompts disabled",
        "permission denied (publickey)",
        "host key verification failed",
        "invalid username or password",
        "error: 401",
    ]) {
        CloneError::Auth
    } else if has(&[
        "repository not found",
        "does not exist",
        "error: 403",
        "error: 404",
        "access denied",
    ]) {
        CloneError::NotFound
    } else if has(&[
        "could not resolve host",
        "unable to access",
        "timed out",
        "connection refused",
        "network is unreachable",
        "early eof",
        "failed to connect",
    ]) {
        CloneError::Network
    } else {
        CloneError::Failed
    }
}

/// The sibling folder a clone is made in before it is renamed into place, so
/// the real path is only ever absent or complete, even after a crash.
pub const PARTIAL_SUFFIX: &str = ".octoloco-partial";

fn partial_of(target: &Path) -> Option<std::path::PathBuf> {
    let name = target.file_name()?.to_str()?;
    Some(target.with_file_name(format!("{name}{PARTIAL_SUFFIX}")))
}

/// Removes leftover partial clones (an app crash mid-clone) under `root`'s
/// org folders. Only folders ending in [`PARTIAL_SUFFIX`] are touched.
pub fn clean_partials(root: &Path) -> usize {
    let mut n = 0;
    let Ok(orgs) = std::fs::read_dir(root) else {
        return 0;
    };
    for org in orgs.flatten() {
        let Ok(entries) = std::fs::read_dir(org.path()) else {
            continue;
        };
        for e in entries.flatten() {
            if e.file_name().to_string_lossy().ends_with(PARTIAL_SUFFIX)
                && std::fs::remove_dir_all(e.path()).is_ok()
            {
                n += 1;
            }
        }
    }
    n
}

/// Clones `url` into `target` (which must not exist; its parent is created),
/// calling `on_line` for each progress record git writes.
pub fn clone_streaming(
    git: &Git,
    url: &str,
    target: &Path,
    cancel: &AtomicBool,
    on_line: impl FnMut(String),
) -> Result<(), CloneError> {
    clone_streaming_as(git, url, target, cancel, None, on_line)
}

/// Environment that makes git use `token` for https GitHub, for this one
/// command: a credential helper that reads the token from the child's own
/// environment, so it is never on a command line or in a config file.
pub fn token_env(token: &str) -> Vec<(String, String)> {
    let helper = "!f() { echo username=x-access-token; echo password=$OCTOLOCO_GIT_TOKEN; }; f";
    vec![
        ("GIT_CONFIG_COUNT".into(), "2".into()),
        ("GIT_CONFIG_KEY_0".into(), "credential.helper".into()),
        ("GIT_CONFIG_VALUE_0".into(), String::new()),
        ("GIT_CONFIG_KEY_1".into(), "credential.helper".into()),
        ("GIT_CONFIG_VALUE_1".into(), helper.into()),
        ("OCTOLOCO_GIT_TOKEN".into(), token.into()),
    ]
}

/// [`clone_streaming`] as one account: with a token, git authenticates with it
/// instead of the user's git credentials.
pub fn clone_streaming_as(
    git: &Git,
    url: &str,
    target: &Path,
    cancel: &AtomicBool,
    token: Option<&str>,
    mut on_line: impl FnMut(String),
) -> Result<(), CloneError> {
    if target.exists() {
        return Err(CloneError::Exists);
    }
    let parent = target.parent().ok_or(CloneError::Path)?;
    std::fs::create_dir_all(parent).map_err(|_| CloneError::Path)?;
    let partial = partial_of(target).ok_or(CloneError::Path)?;
    // A leftover from a crashed clone is ours to remove.
    let _ = std::fs::remove_dir_all(&partial);
    let mut cmd = git.command(
        parent,
        &[
            "clone".as_ref(),
            "--progress".as_ref(),
            "--".as_ref(),
            url.as_ref(),
            partial.as_os_str(),
        ],
    );
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    if let Some(t) = token {
        cmd.envs(token_env(t));
    }
    let mut child = cmd.spawn().map_err(|_| CloneError::Spawn)?;
    let mut stderr = child.stderr.take().ok_or(CloneError::Spawn)?;
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let reader = std::thread::spawn(move || {
        let mut buf = [0u8; 1024];
        while let Ok(n) = stderr.read(&mut buf) {
            if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });

    let mut tail: Vec<String> = Vec::new();
    let mut on_line = |l: String| {
        tail.push(l.clone());
        if tail.len() > 6 {
            tail.remove(0);
        }
        on_line(l);
    };
    let mut pending: Vec<u8> = Vec::new();
    let emit = |bytes: &[u8], pending: &mut Vec<u8>, on_line: &mut dyn FnMut(String)| {
        for &b in bytes {
            if b == b'\n' || b == b'\r' {
                if !pending.is_empty() {
                    on_line(String::from_utf8_lossy(pending).into_owned());
                    pending.clear();
                }
            } else {
                pending.push(b);
            }
        }
    };
    let mut cancelled = false;
    loop {
        if cancel.load(Ordering::SeqCst) {
            cancelled = true;
            let _ = child.kill();
            break;
        }
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(chunk) => emit(&chunk, &mut pending, &mut on_line),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let status = child.wait().map_err(|_| CloneError::Spawn)?;
    let _ = reader.join();
    if !cancelled {
        while let Ok(chunk) = rx.try_recv() {
            emit(&chunk, &mut pending, &mut on_line);
        }
        if !pending.is_empty() {
            on_line(String::from_utf8_lossy(&pending).into_owned());
        }
        cancelled = cancel.load(Ordering::SeqCst);
    }
    if cancelled {
        let _ = std::fs::remove_dir_all(&partial);
        return Err(CloneError::Cancelled);
    }
    if !status.success() {
        let _ = std::fs::remove_dir_all(&partial);
        return Err(classify(&tail.join("\n")));
    }
    // Rename into place; something that appeared meanwhile is never overwritten.
    if target.exists() {
        let _ = std::fs::remove_dir_all(&partial);
        return Err(CloneError::Exists);
    }
    std::fs::rename(&partial, target).map_err(|_| {
        let _ = std::fs::remove_dir_all(&partial);
        CloneError::Path
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_repo::Fixture;

    #[test]
    fn clones_a_remote_with_progress_and_leaves_a_working_clone() {
        let f = Fixture::new("clone-ok");
        let url = f.dir.join("remote.git");
        let target = f.dir.join("out").join("acme").join("web");
        let mut lines = Vec::new();
        clone_streaming(
            &Git::system(),
            url.to_str().unwrap(),
            &target,
            &AtomicBool::new(false),
            |l| lines.push(l),
        )
        .unwrap();
        assert!(target.join(".git").exists());
        assert!(!lines.is_empty(), "git reports progress on stderr");
    }

    #[test]
    fn refuses_an_existing_target_without_touching_it() {
        let f = Fixture::new("clone-exists");
        let url = f.dir.join("remote.git");
        let got = clone_streaming(
            &Git::system(),
            url.to_str().unwrap(),
            &f.clone,
            &AtomicBool::new(false),
            |_| {},
        );
        assert_eq!(got, Err(CloneError::Exists));
        assert!(f.clone.join(".git").exists());
    }

    #[test]
    fn a_failed_clone_removes_its_folder() {
        let f = Fixture::new("clone-fail");
        let target = f.dir.join("out").join("nope");
        let got = clone_streaming(
            &Git::system(),
            "/definitely/not/a/repo",
            &target,
            &AtomicBool::new(false),
            |_| {},
        );
        assert_eq!(got, Err(CloneError::NotFound));
        assert!(!target.exists());
    }

    #[test]
    fn a_token_reaches_git_only_through_the_environment() {
        let env = token_env("gho_abc");
        assert!(
            env.iter()
                .any(|(k, v)| k == "OCTOLOCO_GIT_TOKEN" && v == "gho_abc")
        );
        // The helper names the variable, never the value.
        let helper = env.iter().find(|(k, _)| k == "GIT_CONFIG_VALUE_1").unwrap();
        assert!(!helper.1.contains("gho_abc"));
    }

    #[test]
    fn git_messages_are_classified() {
        use CloneError::*;
        for (text, want) in [
            (
                "fatal: could not read Username for 'https://github.com': terminal prompts disabled",
                Auth,
            ),
            (
                "remote: Invalid username or password.\nfatal: Authentication failed for 'https://github.com/a/b.git/'",
                Auth,
            ),
            ("git@github.com: Permission denied (publickey).", Auth),
            ("Host key verification failed.", Auth),
            (
                "remote: Repository not found.\nfatal: repository 'https://github.com/a/b.git/' not found",
                NotFound,
            ),
            (
                "fatal: unable to access 'https://github.com/a/b.git/': The requested URL returned error: 403",
                NotFound,
            ),
            (
                "fatal: unable to access 'https://github.com/a/b.git/': Could not resolve host: github.com",
                Network,
            ),
            ("fatal: write error: No space left on device", Disk),
            ("something else entirely", Failed),
        ] {
            assert_eq!(classify(text), want, "{text}");
        }
    }

    #[test]
    fn the_clone_is_made_in_a_partial_sibling_and_renamed_into_place() {
        let f = Fixture::new("clone-partial");
        let url = f.dir.join("remote.git");
        let target = f.dir.join("out").join("acme").join("web");
        clone_streaming(
            &Git::system(),
            url.to_str().unwrap(),
            &target,
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        assert!(target.join(".git").exists());
        assert!(!partial_of(&target).unwrap().exists());
    }

    #[test]
    fn a_crash_leftover_is_replaced_on_the_next_clone_and_cleaned_on_start() {
        let f = Fixture::new("clone-leftover");
        let url = f.dir.join("remote.git");
        let root = f.dir.join("out");
        let target = root.join("acme").join("web");
        let stale = partial_of(&target).unwrap();
        std::fs::create_dir_all(&stale).unwrap();
        std::fs::write(stale.join("junk"), "x").unwrap();
        // The real path is untouched by the leftover; start-up removes it.
        assert!(!target.exists());
        assert_eq!(clean_partials(&root), 1);
        assert!(!stale.exists());
        // And a leftover met at clone time is simply replaced.
        std::fs::create_dir_all(&stale).unwrap();
        clone_streaming(
            &Git::system(),
            url.to_str().unwrap(),
            &target,
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        assert!(target.join(".git").exists() && !target.join("junk").exists());
    }

    #[test]
    fn a_cancel_removes_the_half_made_folder() {
        let f = Fixture::new("clone-cancel");
        let url = f.dir.join("remote.git");
        let target = f.dir.join("out").join("cancelled");
        let cancel = AtomicBool::new(true);
        let got = clone_streaming(
            &Git::system(),
            url.to_str().unwrap(),
            &target,
            &cancel,
            |_| {},
        );
        assert_eq!(got, Err(CloneError::Cancelled));
        assert!(!target.exists());
    }
}
