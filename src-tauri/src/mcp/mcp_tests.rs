//! U82: the protocol, in both of its forms, and the switch.

use super::*;

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn dir(tag: &str) -> Dir {
    let d = std::env::temp_dir().join(format!("octoloco-mcp-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Dir(d)
}

fn server(d: &Dir) -> Server {
    Server {
        db_path: Some(d.0.join(DB_FILE_NAME)),
        client: None,
    }
}

fn ask(s: &mut Server, method: &str, params: Value) -> Value {
    let msg = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    s.message(&msg).unwrap()
}

fn list_prs(s: &mut Server) -> (String, bool) {
    let r = &ask(s, "tools/call", json!({ "name": "list_prs" }))["result"];
    (
        r["content"][0]["text"].as_str().unwrap().into(),
        r["isError"].as_bool().unwrap(),
    )
}

#[test]
fn u82_the_data_folder_is_the_apps() {
    let conf: Value = serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
    assert_eq!(conf["identifier"], IDENTIFIER);
}

#[test]
fn u82_older_clients_get_their_handshake() {
    let d = dir("legacy");
    let mut s = server(&d);
    let init = |s: &mut Server, v: &str| {
        ask(
            s,
            "initialize",
            json!({ "protocolVersion": v, "capabilities": {}, "clientInfo": { "name": "helper\n", "version": "1" } }),
        )["result"]
            .clone()
    };
    for v in LEGACY {
        assert_eq!(init(&mut s, v)["protocolVersion"], v);
    }
    let r = init(&mut s, "1999-01-01");
    assert_eq!(r["protocolVersion"], LEGACY[0]);
    assert_eq!(r["capabilities"], json!({ "tools": {} }));
    assert!(r.get("resultType").is_none());
    assert_eq!(s.client.as_deref(), Some("helper"));
    let note = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
    assert_eq!(s.message(&note), None);
    assert_eq!(ask(&mut s, "ping", Value::Null)["result"], json!({}));
}

#[test]
fn u82_newer_clients_say_the_version_each_time() {
    let d = dir("modern");
    let mut s = server(&d);
    let meta = |v: &str| json!({ "_meta": { VERSION_KEY: v, "io.modelcontextprotocol/clientCapabilities": {} } });
    let r = ask(&mut s, "server/discover", meta(MODERN));
    assert_eq!(r["result"]["supportedVersions"], json!([MODERN]));
    let r = ask(&mut s, "tools/list", meta(MODERN));
    let r = &r["result"];
    assert_eq!(r["resultType"], "complete");
    assert_eq!(r["cacheScope"], "public");
    assert_eq!(r["_meta"][SERVER_KEY]["name"], "octoloco");
    assert!(!r["tools"].as_array().unwrap().is_empty());
    let e = ask(&mut s, "tools/list", meta("1900-01-01"));
    assert_eq!(e["error"]["code"], UNSUPPORTED_VERSION);
    assert_eq!(
        e["error"]["data"],
        json!({ "supported": [MODERN], "requested": "1900-01-01" })
    );
}

#[test]
fn u82_what_is_not_a_request_is_an_error_not_an_end() {
    let d = dir("lines");
    let mut s = server(&d);
    let input = b"nope\n\n{\"id\":1}\n{\"jsonrpc\":\"2.0\",\"id\":\"x\",\"method\":\"a/b\"}\n[{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"ping\"}]\n{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{\"name\":\"submit_review\"}}";
    let mut out = Vec::new();
    serve(&mut s, &input[..], &mut out).unwrap();
    let got: Vec<Value> = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(got.len(), 5);
    assert_eq!(got[0]["error"]["code"], PARSE);
    assert_eq!(got[1]["error"]["code"], INVALID_REQUEST);
    assert_eq!(
        (&got[2]["id"], &got[2]["error"]["code"]),
        (&json!("x"), &json!(NO_METHOD))
    );
    assert_eq!(got[3][0]["id"], 3);
    assert_eq!(got[4]["error"]["code"], INVALID_PARAMS);
}

#[test]
fn u82_nothing_is_read_before_the_user_switches_it_on() {
    let d = dir("switch");
    let mut s = server(&d);
    // No database: this must not make one.
    assert!(list_prs(&mut s).0.contains("open it once"));
    assert!(!d.0.join(DB_FILE_NAME).exists());

    crate::dev_seed::seed_dir(&d.0).unwrap();
    let (text, failed) = list_prs(&mut s);
    assert!(
        failed && text.contains("Settings > AI assistants"),
        "{text}"
    );

    let set = |on| {
        let db = Db::open(&d.0.join(DB_FILE_NAME)).unwrap();
        crate::commands::assistant::set_enabled_with(&db, on).unwrap();
    };
    set(true);
    let (text, failed) = list_prs(&mut s);
    assert!(!failed && text.contains('#'), "{text}");
    // Off again works at once, on a server that is running.
    set(false);
    assert!(list_prs(&mut s).1);
}

#[test]
fn u82_only_the_app_changes_the_schema() {
    let d = dir("schema");
    let path = d.0.join(DB_FILE_NAME);
    drop(Db::open(&path).unwrap());
    let set = |v: usize| {
        rusqlite::Connection::open(&path)
            .unwrap()
            .pragma_update(None, "user_version", v as i64)
            .unwrap();
    };
    let now = crate::db::schema_version();
    set(now - 1);
    assert!(matches!(Db::open_ready(&path), Err(DbError::NotReady)));
    set(now + 1);
    assert!(matches!(Db::open_ready(&path), Err(DbError::TooNew { .. })));
    set(now);
    assert!(Db::open_ready(&path).is_ok());
}

#[test]
fn u82_a_client_is_shown_by_a_clean_name() {
    let name = |v: Value| client_name(Some(&v));
    assert_eq!(
        name(json!({ "name": "a", "title": "A b" })).as_deref(),
        Some("A b")
    );
    assert_eq!(name(json!({ "name": "x".repeat(99) })).unwrap().len(), 40);
    assert_eq!(name(json!({ "name": " \u{7} " })), None);
}
