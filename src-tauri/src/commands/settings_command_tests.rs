//! U17/U18 (#151): typed settings commands persist local values and affect ticks.

use super::*;
use std::path::PathBuf;

struct TempDb {
    db: Db,
    dir: PathBuf,
}

impl Drop for TempDb {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn temp_db(tag: &str) -> TempDb {
    let dir = std::env::temp_dir().join(format!("octoloco-a151-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("t.db")).unwrap();
    TempDb { db, dir }
}

#[test]
fn settings_commands_read_defaults_and_round_trip_d3_editor_and_terminal_values() {
    let t = temp_db("roundtrip");
    let defaults = get_settings_with(&t.db).unwrap();
    assert_eq!(defaults, SettingsView::default());
    assert_eq!(defaults.editor, "");
    assert_eq!(defaults.terminal, "");

    let settings = SettingsView {
        stale_days: 14,
        sync_interval_s: 45,
        sweep_interval_s: 900,
        worktree_root: "/tmp/worktrees".into(),
        muted_bots: vec!["ci-bot".into()],
        ignored_checks: vec!["owners".into()],
        hide_drafts: true,
        editor: "code --wait".into(),
        terminal: "kitty --single-instance".into(),
    };
    set_settings_with(&t.db, &settings).unwrap();
    assert_eq!(get_settings_with(&t.db).unwrap(), settings);
}

#[test]
fn settings_commands_reject_invalid_editor_and_terminal_without_echoing_values() {
    let t = temp_db("invalid");
    let editor_secret = format!("editor-{}", "x".repeat(513));
    let mut settings = SettingsView {
        editor: editor_secret.clone(),
        ..SettingsView::default()
    };
    let error = set_settings_with(&t.db, &settings).unwrap_err();
    assert_eq!(error, SettingsError::InvalidEditor);
    assert!(
        !serde_json::to_string(&error)
            .unwrap()
            .contains(&editor_secret)
    );

    let terminal_secret = "terminal\nsecret".to_string();
    settings.editor.clear();
    settings.terminal = terminal_secret.clone();
    let error = set_settings_with(&t.db, &settings).unwrap_err();
    assert_eq!(error, SettingsError::InvalidTerminal);
    assert!(
        !serde_json::to_string(&error)
            .unwrap()
            .contains(&terminal_secret)
    );
}

#[test]
fn changed_sync_interval_is_read_by_the_next_scheduler_tick_without_restart() {
    let t = temp_db("interval");
    let before = crate::commands::triggers::read_interval(&t.db);
    assert_eq!(
        before,
        crate::commands::triggers::interval_from_setting(120)
    );
    let settings = SettingsView {
        sync_interval_s: 37,
        ..SettingsView::default()
    };
    set_settings_with(&t.db, &settings).unwrap();
    assert_eq!(
        crate::commands::triggers::read_interval(&t.db),
        crate::commands::triggers::interval_from_setting(37)
    );
}

#[test]
fn settings_commands_are_registered_and_generated_bindings_match() {
    let path =
        std::env::temp_dir().join(format!("octoloco-a151-bindings-{}.ts", std::process::id()));
    crate::ipc_builder()
        .export(specta_typescript::Typescript::default(), &path)
        .expect("export bindings");
    let fresh = std::fs::read_to_string(&path).expect("read fresh bindings");
    let _ = std::fs::remove_file(&path);
    let committed = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(crate::BINDINGS_PATH),
    )
    .expect("read committed bindings");
    for bindings in [&fresh, &committed] {
        assert!(bindings.contains("getSettings:"));
        assert!(bindings.contains("setSettings:"));
        assert!(bindings.contains("export type SettingsError ="));
        assert!(bindings.contains("editor: string"));
        assert!(bindings.contains("terminal: string"));
    }
    assert_eq!(fresh, committed, "run UPDATE_BINDINGS=1 cargo test");
}
