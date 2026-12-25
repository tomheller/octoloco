//! `#[tauri::command]` handlers, grouped by area.

pub mod accounts;
pub mod assistant;
pub mod ci_notes;
pub mod clones;
pub mod detail;
pub mod disposition;
pub mod editor_test;
pub mod fix;
pub mod gh_status;
pub mod inbox;
pub mod local_review;
pub mod logging;
pub mod notify;
pub mod notify_digest;
pub mod notify_quiet;
#[cfg(test)]
mod notify_quiet_tests;
pub mod notify_sound;
#[cfg(test)]
mod notify_sound_tests;
pub mod orgs;
pub mod ping;
pub mod reminders;
pub mod repo_catalog;
pub mod repo_ignore;
pub mod repo_map;
pub mod repo_mute;
pub mod repos;
pub mod retention;
pub mod retention_schedule;
#[cfg(test)]
mod retention_schedule_tests;
#[cfg(test)]
mod retention_tests;
pub mod review;
pub mod review_draft;
pub mod routing;
#[cfg(test)]
mod routing_tests;
pub mod saved_filter;
pub mod session_plan;
pub mod settings;
pub mod stack;
pub mod sync;
pub mod sync_status;
pub mod teams;
pub mod tray;
pub mod tray_assets;
pub mod tray_icons;
pub mod tray_popover;
pub mod triggers;
pub mod updates;
pub mod viewed;
pub mod workspace;
pub mod worktree;

#[cfg(test)]
mod opener_tests;

#[cfg(test)]
mod editor_test_tests;
