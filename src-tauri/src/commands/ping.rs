use serde::{Deserialize, Serialize};
use specta::Type;

/// Reply to the `ping` round-trip used to prove the typed IPC wiring.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Pong {
    pub message: String,
    pub app_version: String,
}

/// Echoes a greeting back with the app version.
#[tauri::command]
#[specta::specta]
pub fn ping(name: String) -> Pong {
    Pong {
        message: format!("pong, {name}"),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ping_echoes_name_and_version() {
        let reply = ping("octo".to_string());
        assert_eq!(reply.message, "pong, octo");
        assert_eq!(reply.app_version, env!("CARGO_PKG_VERSION"));
    }
}
