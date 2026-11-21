//! U9 (#142): the official Tauri opener plugin is registered so "Open in
//! browser" works, with the narrowest URL-only permission. A cheap guard
//! over the config and source: the plugin's behaviour is covered upstream.

const CAPABILITY: &str = include_str!("../../capabilities/default.json");
const LIB: &str = include_str!("../lib.rs");
const MANIFEST: &str = include_str!("../../Cargo.toml");

fn permissions() -> Vec<String> {
    let v: serde_json::Value = serde_json::from_str(CAPABILITY).expect("default.json is JSON");
    v["permissions"]
        .as_array()
        .expect("permissions is a list")
        .iter()
        .filter_map(|p| p.as_str().map(String::from))
        .collect()
}

#[test]
fn u9_142_c1_the_builder_registers_the_opener_plugin() {
    assert!(
        LIB.contains(".plugin(tauri_plugin_opener::init())"),
        "lib.rs does not register tauri_plugin_opener::init()"
    );
}

#[test]
fn u9_142_c2_the_window_may_open_urls_only() {
    let perms = permissions();
    assert!(perms.iter().any(|p| p == "core:default"), "{perms:?}");
    assert!(
        perms.iter().any(|p| p == "opener:allow-open-url"),
        "{perms:?}"
    );
    assert!(!perms.iter().any(|p| p == "opener:default"), "{perms:?}");
    assert!(
        !perms.iter().any(
            |p| p.starts_with("opener:allow-open-path") || p.starts_with("opener:allow-reveal")
        ),
        "file-path opening granted: {perms:?}"
    );
}

#[test]
fn u9_142_c3_the_manifest_declares_the_plugin() {
    assert!(
        MANIFEST
            .lines()
            .any(|l| l.trim_start().starts_with("tauri-plugin-opener =")),
        "Cargo.toml does not declare tauri-plugin-opener"
    );
}
