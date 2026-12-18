//! U9 (#142): the official Tauri opener plugin is registered so "Open in
//! browser" works. The window may open http and https URLs only: the bare
//! `opener:allow-open-url` has an empty scope (every open is refused), so
//! it is granted with an explicit http/https scope, and neither
//! `opener:default` nor `allow-default-urls` (mailto, tel) nor any path or
//! reveal permission. A cheap guard over config and source: the plugin's
//! behaviour is covered upstream.

use serde_json::Value;

const CAPABILITY: &str = include_str!("../../capabilities/default.json");
const LIB: &str = include_str!("../lib.rs");
const MANIFEST: &str = include_str!("../../Cargo.toml");

fn permissions() -> Vec<Value> {
    let v: Value = serde_json::from_str(CAPABILITY).expect("default.json is JSON");
    v["permissions"]
        .as_array()
        .expect("permissions is a list")
        .clone()
}

/// A permission entry's identifier: the string itself, or an object
/// entry's `identifier`.
fn identifier(p: &Value) -> &str {
    match p {
        Value::String(s) => s,
        Value::Object(o) => o
            .get("identifier")
            .and_then(Value::as_str)
            .expect("object permission has an identifier"),
        other => panic!("unexpected permission entry {other}"),
    }
}

#[test]
fn u9_142_c1_the_builder_registers_the_opener_plugin() {
    assert!(
        LIB.contains(".plugin(tauri_plugin_opener::init())"),
        "lib.rs does not register tauri_plugin_opener::init()"
    );
}

#[test]
fn u9_142_c2_core_default_is_kept() {
    assert!(
        permissions()
            .iter()
            .any(|p| p == &Value::String("core:default".into())),
        "core:default missing"
    );
}

#[test]
fn u9_142_c2_open_url_is_scoped_to_http_https_and_the_claude_new_session_link_exactly() {
    let perms = permissions();
    let open: Vec<&Value> = perms
        .iter()
        .filter(|p| identifier(p) == "opener:allow-open-url")
        .collect();
    assert_eq!(open.len(), 1, "one opener:allow-open-url entry: {perms:?}");
    let entry = open[0]
        .as_object()
        .expect("opener:allow-open-url is granted with a scope, not as a bare string");
    let mut urls: Vec<&str> = entry["allow"]
        .as_array()
        .expect("allow is a list")
        .iter()
        .map(|a| {
            assert_eq!(a.as_object().map(|o| o.len()), Some(1), "{a}");
            a["url"].as_str().expect("allow entry has a url")
        })
        .collect();
    urls.sort_unstable();
    // claude://code/new? is the Open in Claude hand-off; no other claude:// path is allowed.
    assert_eq!(urls, vec!["claude://code/new?*", "http://*", "https://*"]);
    assert!(entry.get("deny").is_none(), "{entry:?}");
}

#[test]
fn u9_142_c2_no_wider_opener_permission_is_granted() {
    for p in permissions() {
        let id = identifier(&p);
        assert!(
            id != "opener:default"
                && id != "opener:allow-default-urls"
                && !id.starts_with("opener:allow-open-path")
                && !id.starts_with("opener:allow-reveal"),
            "too wide: {id}"
        );
    }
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
