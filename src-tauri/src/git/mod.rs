//! Local git (W): clone-root scanning and worktree management, spawning the
//! `git` CLI with argument arrays, never a shell. Owned by the git lane.

pub mod clone;
pub mod clone_scan;
pub mod cmd;
pub mod find;
pub mod map;
pub mod moved;
pub mod open;
pub mod open_worktree;
pub mod progress;
pub mod reading;
pub mod reconcile;
pub mod review;
pub mod suggestion;
pub mod worktree;

#[cfg(test)]
mod open_tests;
#[cfg(test)]
mod open_worktree_tests;
#[cfg(test)]
mod progress_tests;
#[cfg(test)]
mod reconcile_tests;
#[cfg(test)]
pub(crate) mod test_repo;

pub use cmd::GitError;
pub use open_worktree::{Worktree, open_in_worktree};
pub use reconcile::{ReconcileReport, reconcile_worktrees};
