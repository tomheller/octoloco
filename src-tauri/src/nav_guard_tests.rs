use super::*;

fn u(s: &str) -> Url {
    Url::parse(s).unwrap()
}

#[test]
fn the_apps_own_pages_may_load() {
    for ok in [
        "tauri://localhost/",
        "tauri://localhost/#/inbox",
        "http://tauri.localhost/",
        "https://tauri.localhost/index.html",
        "http://localhost:1420/",
        "http://localhost:1420/#settings",
        "http://127.0.0.1:1420/",
        "about:blank",
    ] {
        assert!(is_app_url(&u(ok)), "{ok}");
    }
}

#[test]
fn a_link_away_from_the_app_is_refused() {
    for bad in [
        "https://github.com/acme/web/pull/412",
        "http://example.com/",
        "https://localhost.evil.example/",
        "https://tauri.localhost.evil.example/",
        "https://evil.example/?next=http://localhost/",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "data:text/html,<p>hi</p>",
        "ftp://example.com/",
        "about:srcdoc",
        "blob:https://example.com/1234",
    ] {
        assert!(!is_app_url(&u(bad)), "{bad}");
    }
}

#[test]
fn only_real_web_links_go_to_the_browser() {
    assert!(is_web_url(&u("https://github.com/acme/web/pull/412")));
    assert!(is_web_url(&u("http://example.com/")));
    assert!(!is_web_url(&u("tauri://localhost/")));
    assert!(!is_web_url(&u("http://localhost:1420/")));
    assert!(!is_web_url(&u("file:///etc/passwd")));
    assert!(!is_web_url(&u("javascript:alert(1)")));
}
