//! Worktree creation with streamed progress and cancellation (W9).
//!
//! Runs `git worktree add --detach`, forwards each line git
//! writes to stderr as an event, and honours a cancel flag by killing git
//! and removing the partial directory. (`git worktree add` has no
//! `--progress` flag; it reports its steps on stderr, which is streamed.)

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use super::worktree::{Git, WorktreeError, prepare_target};

/// One step of a worktree creation, in the order they are emitted:
/// `Started`, zero or more `Line`, then `Done`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    Started {
        path: PathBuf,
    },
    /// A progress line from git (one `\r`- or `\n`-terminated record).
    Line(String),
    Done {
        path: PathBuf,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProgressError {
    #[error("worktree creation was cancelled")]
    Cancelled,
    #[error(transparent)]
    Worktree(#[from] WorktreeError),
}

/// Creates a detached worktree like `create_worktree`, calling `on_event`
/// as it goes. When `cancel` is set (checked while git runs and once more
/// when it exits) git is killed, the partial directory is removed, the
/// worktree registration is pruned, and `Cancelled` is returned.
pub fn create_worktree_streaming(
    git: &Git,
    clone: &Path,
    root: &Path,
    rel: &Path,
    git_ref: &str,
    cancel: &AtomicBool,
    mut on_event: impl FnMut(Progress),
) -> Result<PathBuf, ProgressError> {
    let target = prepare_target(git, clone, root, rel, git_ref)?;
    let mut cmd = git.command(
        clone,
        &[
            "worktree".as_ref(),
            "add".as_ref(),
            "--detach".as_ref(),
            "--".as_ref(),
            target.as_os_str(),
            git_ref.as_ref(),
        ],
    );
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|_| WorktreeError::Spawn)?;
    let mut stderr = child.stderr.take().ok_or(WorktreeError::Spawn)?;
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let reader = std::thread::spawn(move || {
        let mut buf = [0u8; 1024];
        while let Ok(n) = stderr.read(&mut buf) {
            if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });

    on_event(Progress::Started {
        path: target.clone(),
    });
    let mut pending: Vec<u8> = Vec::new();
    let emit = |bytes: &[u8], pending: &mut Vec<u8>, on_event: &mut dyn FnMut(Progress)| {
        for &b in bytes {
            if b == b'\n' || b == b'\r' {
                if !pending.is_empty() {
                    on_event(Progress::Line(
                        String::from_utf8_lossy(pending).into_owned(),
                    ));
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
            Ok(chunk) => emit(&chunk, &mut pending, &mut on_event),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let status = child.wait().map_err(|_| WorktreeError::Spawn)?;
    let _ = reader.join();
    if !cancelled {
        // Drain what arrived before the reader finished.
        while let Ok(chunk) = rx.try_recv() {
            emit(&chunk, &mut pending, &mut on_event);
        }
        if !pending.is_empty() {
            on_event(Progress::Line(
                String::from_utf8_lossy(&pending).into_owned(),
            ));
        }
        cancelled = cancel.load(Ordering::SeqCst);
    }
    if cancelled {
        cleanup(git, clone, &target);
        return Err(ProgressError::Cancelled);
    }
    if !status.success() {
        cleanup(git, clone, &target);
        return Err(WorktreeError::Git { op: "worktree add" }.into());
    }
    on_event(Progress::Done {
        path: target.clone(),
    });
    Ok(target)
}

/// Removes a partial or cancelled worktree directory and its registration.
///
/// A killed `git worktree add` leaves its entry locked with the reason
/// `initializing`, which `worktree prune` skips; unlock it first so the
/// prune below drops the entry once the directory is gone.
pub(super) fn cleanup(git: &Git, clone: &Path, target: &Path) {
    let _ = git.run(
        clone,
        "worktree unlock",
        &["worktree".as_ref(), "unlock".as_ref(), target.as_os_str()],
    );
    let _ = std::fs::remove_dir_all(target);
    let _ = git.run(
        clone,
        "worktree prune",
        &["worktree".as_ref(), "prune".as_ref()],
    );
}
