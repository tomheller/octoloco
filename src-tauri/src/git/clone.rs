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
}

/// Clones `url` into `target` (which must not exist; its parent is created),
/// calling `on_line` for each progress record git writes.
pub fn clone_streaming(
    git: &Git,
    url: &str,
    target: &Path,
    cancel: &AtomicBool,
    mut on_line: impl FnMut(String),
) -> Result<(), CloneError> {
    if target.exists() {
        return Err(CloneError::Exists);
    }
    let parent = target.parent().ok_or(CloneError::Path)?;
    std::fs::create_dir_all(parent).map_err(|_| CloneError::Path)?;
    let mut cmd = git.command(
        parent,
        &[
            "clone".as_ref(),
            "--progress".as_ref(),
            "--".as_ref(),
            url.as_ref(),
            target.as_os_str(),
        ],
    );
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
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
        let _ = std::fs::remove_dir_all(target);
        return Err(CloneError::Cancelled);
    }
    if !status.success() {
        let _ = std::fs::remove_dir_all(target);
        return Err(CloneError::Failed);
    }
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
        assert_eq!(got, Err(CloneError::Failed));
        assert!(!target.exists());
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
