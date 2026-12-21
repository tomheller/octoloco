//! The app window never leaves the app. Every screen is one page; a link that
//! navigates the webview (a middle click on an anchor, a dropped URL, a script
//! setting `location`) would replace the app with a web page and leave no way
//! back, since the window has no address bar. This plugin vetoes any navigation
//! away from the app's own pages and hands real web links to the default
//! browser instead.

use tauri::Url;
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{Manager, Runtime, Webview};

/// True when `url` is one of the app's own pages: the packaged app
/// (`tauri://localhost`, `http(s)://tauri.localhost` on Windows and Android) or
/// the dev server on localhost. Paths and fragments do not matter, only where
/// the page comes from.
pub fn is_app_url(url: &Url) -> bool {
    match url.scheme() {
        "tauri" => true,
        "about" => url.as_str() == "about:blank",
        "http" | "https" => matches!(
            url.host_str(),
            Some("localhost" | "tauri.localhost" | "127.0.0.1" | "[::1]")
        ),
        _ => false,
    }
}

/// True for a link worth handing to the browser.
pub fn is_web_url(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https") && !is_app_url(url)
}

fn on_navigation<R: Runtime>(webview: &Webview<R>, url: &Url) -> bool {
    if is_app_url(url) {
        return true;
    }
    if is_web_url(url) {
        use tauri_plugin_opener::OpenerExt;
        let _ = webview
            .app_handle()
            .opener()
            .open_url(url.as_str(), None::<&str>);
    }
    false
}

/// The plugin: allow the app's own pages, refuse everything else.
pub fn plugin<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("octoloco-nav-guard")
        .on_navigation(on_navigation::<R>)
        .build()
}

#[cfg(test)]
#[path = "nav_guard_tests.rs"]
mod tests;
