//! Octoloco: app setup, state and command registration.

pub mod commands;
pub mod db;
pub mod dev_seed;
pub mod events;
pub mod gh;
pub mod git;
pub mod inbox;
pub mod mcp;
pub mod nav_guard;
pub mod platform;
pub mod settings;
pub mod sync;
#[cfg(test)]
mod testutil;

use std::sync::Arc;
use std::time::Duration;

use tauri::Manager;
use tauri_specta::{Builder, collect_commands};

/// Builds the typed IPC layer. Shared by `run` and the bindings test so both
/// see the same command and event lists.
pub fn ipc_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new()
        .commands(collect_commands![
            commands::ping::ping,
            commands::gh_status::check_gh,
            commands::gh_status::get_gh_status,
            commands::gh_status::refresh_gh_status,
            commands::triggers::refresh,
            commands::sync_status::sync_status,
            commands::accounts::list_accounts,
            commands::accounts::set_account_enabled,
            commands::accounts::set_org_account,
            commands::orgs::list_orgs,
            commands::orgs::refresh_orgs,
            commands::orgs::set_org_enabled,
            commands::inbox::inbox_list,
            commands::session_plan::plan_review_session,
            commands::session_plan::record_review_session,
            commands::inbox::inbox_counts,
            commands::reminders::set_pr_reminder,
            commands::reminders::clear_pr_reminder,
            commands::reminders::get_pr_reminder,
            commands::reminders::list_pr_reminders,
            commands::settings::get_settings,
            commands::settings::set_settings,
            commands::notify::get_notifications_enabled,
            commands::notify::set_notifications_enabled,
            commands::updates::check_for_update,
            commands::updates::install_update,
            commands::updates::restart_app,
            commands::updates::app_version,
            commands::updates::get_update_checks,
            commands::updates::set_update_checks,
            commands::notify_sound::get_sound_alerts,
            commands::notify_sound::set_sound_alerts,
            commands::notify_sound::send_test_notification,
            commands::notify_digest::get_notify_digest,
            commands::notify_digest::set_notify_digest,
            commands::notify_quiet::get_notify_reasons,
            commands::notify_quiet::set_notify_reasons,
            commands::notify_quiet::get_quiet_hours,
            commands::notify_quiet::set_quiet_hours,
            commands::clones::scan_clones,
            commands::clones::set_repo_local_path,
            commands::tray_popover::tray_popover_view,
            commands::workspace::list_workspaces,
            commands::workspace::create_workspace,
            commands::workspace::rename_workspace,
            commands::workspace::delete_workspace,
            commands::repo_ignore::set_repo_ignored,
            commands::repo_mute::set_repo_muted,
            commands::repo_mute::list_workspace_repos,
            commands::editor_test::test_configured_command,
            commands::local_review::get_pr_note,
            commands::local_review::set_pr_note,
            commands::local_review::get_pr_checklist,
            commands::local_review::set_pr_checklist,
            commands::viewed::mark_pr_viewed,
            commands::viewed::mark_talk_seen,
            commands::review::open_review,
            commands::review::review_file,
            commands::review::review_image,
            commands::review::set_file_viewed,
            commands::review::set_reviewed,
            commands::review_draft::comment_hunks,
            commands::review_draft::add_review_draft,
            commands::review_draft::update_review_draft,
            commands::review_draft::staged_news,
            commands::assistant::assistant_setup,
            commands::assistant::set_assistant_enabled,
            commands::review_draft::delete_review_draft,
            commands::review_draft::set_review_summary,
            commands::review::moved_code,
            commands::stack::pr_stack,
            commands::fix::full_threads,
            commands::fix::apply_suggestion,
            commands::fix::open_in_editor,
            commands::fix::set_thread_done,
            commands::review::find_in_repo,
            commands::review::repo_file,
            commands::ci_notes::ci_notes,
            commands::review_draft::submit_review,
            commands::review_draft::set_draft_private,
            commands::review_draft::send_reply,
            commands::review_draft::send_comment,
            commands::review_draft::ask_again,
            commands::review_draft::resolve_thread,
            commands::saved_filter::list_saved_filters,
            commands::saved_filter::save_saved_filter,
            commands::saved_filter::remove_saved_filter,
            commands::detail::get_pr_detail,
            commands::disposition::mark_done,
            commands::disposition::snooze,
            commands::disposition::unsnooze,
            commands::disposition::pin,
            commands::disposition::unpin,
            commands::disposition::undo,
            commands::worktree::list_worktrees,
            commands::worktree::scan_worktrees,
            commands::worktree::open_worktree,
            commands::worktree::cancel_open_worktree,
            commands::worktree::remove_worktree,
            commands::worktree::launch_worktree,
            commands::repos::list_repos,
            commands::repo_map::repo_map,
            commands::repo_map::refresh_repo_map,
            commands::repo_catalog::list_repo_orgs,
            commands::repo_catalog::refresh_repo_catalog,
            commands::repos::clone_repo,
            commands::repos::cancel_clone_repo
        ])
        .events(events::app_events())
}

/// Path of the generated TypeScript bindings, relative to `src-tauri/`.
pub const BINDINGS_PATH: &str = "../src/lib/bindings.ts";

/// Runs the Tauri application.
///
/// # Panics
/// Panics if the Tauri runtime fails to start, which leaves nothing to recover.
pub fn run() {
    let builder = ipc_builder();

    #[cfg(debug_assertions)]
    builder
        .export(specta_typescript::Typescript::default(), BINDINGS_PATH)
        .expect("failed to export TypeScript bindings");

    tauri::Builder::default()
        // "Open in browser" (U9): the web side calls plugin:opener|open_url.
        .plugin(tauri_plugin_opener::init())
        // The window never navigates away from the app; web links go to the browser.
        .plugin(nav_guard::plugin())
        // Native notifications: new Needs-me PRs (N10), sound alerts and quick actions (N14).
        .plugin(tauri_plugin_notification::init())
        // In-app updates: signed bundles from the GitHub releases feed.
        .plugin(tauri_plugin_updater::Builder::new().build())
        // Startup failures (an unreadable or too-new database) are shown in a dialog.
        .plugin(tauri_plugin_dialog::init())
        .manage(commands::updates::PendingUpdate::default())
        .invoke_handler(builder.invoke_handler())
        .setup(move |app| {
            init_logging(&app.path().app_log_dir()?)?;
            builder.mount_events(app);
            start_sync(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::ThemeChanged(_) = event {
                commands::tray::on_theme_changed(window.app_handle());
            }
            let Some(sched) = window
                .app_handle()
                .try_state::<Arc<commands::triggers::AppScheduler>>()
            else {
                return;
            };
            if let Some(focus) = commands::triggers::on_window_event(
                &sched,
                event,
                commands::triggers::app_spawner(),
            ) {
                tauri::async_runtime::spawn(focus);
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Octoloco");
}

/// Starts structured logging (N3) in `log_dir`, the app log directory;
/// the first step of `run`'s setup. Returns the log file's path.
pub fn init_logging(log_dir: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    commands::logging::init(log_dir)
}

/// Opens the database, manages the sync scheduler and starts the interval
/// driver (S8).
fn start_sync(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    use commands::sync::SweepPhase;
    use commands::triggers::{
        AppScheduler, AppSyncRunner, SharedClock, TokioSleeper, app_spawner, new_app_scheduler,
        read_interval, run_interval,
    };

    let dir = platform::data_dir(
        app.path().app_data_dir()?,
        std::env::var_os("OCTOLOCO_DATA_DIR"),
    );
    std::fs::create_dir_all(&dir)?;
    let db_path = dir.join(db::DB_FILE_NAME);
    let db = match db::Db::open(&db_path) {
        Ok(db) => Arc::new(db),
        Err(e) => {
            tracing::error!(error = %e, "could not open the database");
            use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
            app.dialog()
                .message(db::open_failure_message(&e, &db_path))
                .title("Octoloco cannot start")
                .kind(MessageDialogKind::Error)
                .blocking_show();
            return Err(e.into());
        }
    };
    // A crash mid-clone leaves a partial folder; remove it.
    commands::repos::clean_partial_clones(&db);
    // Tray (native menu): first model now, refreshed after every sync.
    let tray = commands::tray::start_tray(app, &db)?;
    app.manage(commands::tray::TrayHandle {
        tray: Arc::clone(&tray),
        db: Arc::clone(&db),
    });
    let clock = SharedClock::system();
    let catalog = Arc::new(commands::repo_catalog::CatalogState::default());
    app.manage(Arc::clone(&catalog));
    let runner = AppSyncRunner {
        db: Arc::clone(&db),
        syncer: commands::routing::Routed(commands::routing::SystemClients),
        detail: commands::routing::Routed(commands::routing::SystemClients),
        sweep: SweepPhase::new(commands::routing::Routed(commands::routing::SystemClients)),
        catalog,
        teams: commands::teams::TeamsClock::default(),
        rates: Default::default(),
        sink: commands::tray::TrayRefreshSink {
            // N14: a new Needs-me item plays the alert sound; N10 also
            // raises the native notification for it.
            inner: commands::notify_sound::SoundSink::new(
                commands::notify::NotifySink::new(
                    events::TauriSink(app.handle().clone()),
                    Arc::clone(&db),
                    Arc::new(commands::notify::Notifier::new(Arc::new(
                        commands::notify::PluginNotify(app.handle().clone()),
                    ))),
                ),
                Arc::clone(&db),
                Arc::new(commands::notify_sound::PluginAlert(app.handle().clone())),
            ),
            db: Arc::clone(&db),
            tray,
        },
    };
    // N14: a notification's quick action runs over the database.
    commands::notify_sound::register_quick_actions(app.handle(), Arc::clone(&db))?;
    let interval: Duration = read_interval(&db);
    // The scheduler carries the snooze waker, so every tick wakes expired
    // snoozes without waiting for a sync (I12).
    let sched: Arc<AppScheduler> =
        Arc::new(new_app_scheduler(clock.clone(), runner, interval, &db));
    // Retention (N11, #188): one pass at start, then every 24 hours.
    let retention_db = Arc::clone(&db);
    tauri::async_runtime::spawn(commands::retention_schedule::run_daily(
        move || commands::retention_schedule::run_retention_pass(&retention_db),
        TokioSleeper,
    ));
    app.manage(Arc::clone(&db));
    app.manage(commands::worktree::OpenCancels::default());
    app.manage(Arc::clone(&sched));
    // `OCTOLOCO_NO_SYNC=1` leaves the interval driver off, so a seeded
    // database is not mixed with live GitHub data (`pnpm dev:seed`).
    if platform::flag_on(std::env::var_os("OCTOLOCO_NO_SYNC")) {
        tracing::warn!("OCTOLOCO_NO_SYNC is set: background sync is off");
        return Ok(());
    }
    tauri::async_runtime::spawn(run_interval(
        sched,
        clock.0,
        move || read_interval(&db),
        TokioSleeper,
        app_spawner(),
    ));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs, path::PathBuf};

    fn export_to(path: &std::path::Path) {
        ipc_builder()
            .export(specta_typescript::Typescript::default(), path)
            .expect("export bindings");
    }

    /// The committed bindings must match what the Rust commands generate.
    /// Run with `UPDATE_BINDINGS=1 cargo test` to regenerate them.
    #[test]
    fn generated_bindings_are_up_to_date() {
        let committed = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(BINDINGS_PATH);
        if env::var_os("UPDATE_BINDINGS").is_some() {
            export_to(&committed);
        }
        let fresh = env::temp_dir().join("octoloco-bindings-check.ts");
        export_to(&fresh);
        let want = fs::read_to_string(&fresh).expect("read fresh bindings");
        let have = fs::read_to_string(&committed)
            .expect("src/lib/bindings.ts is missing; run UPDATE_BINDINGS=1 cargo test");
        assert_eq!(
            have, want,
            "bindings are stale; run UPDATE_BINDINGS=1 cargo test"
        );
    }
}
