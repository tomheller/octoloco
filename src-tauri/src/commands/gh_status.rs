//! `check_gh`: reports gh install/auth/scope/rate-limit status to the UI.
//! Read-only: it only calls the allow-listed gh client.

use crate::gh::{
    check::{GhStatus, check_gh as run_check},
    client::{GhClient, RealGhClient},
    error::GhError,
};
use serde::{Deserialize, Serialize};
use specta::Type;

/// Why `check_gh` failed. Codes only: never raw stderr, tokens or env.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum CheckGhError {
    GhMissing,
    NotAuthenticated,
    RateLimited,
    Network,
    GraphQl,
    Parse,
    Forbidden,
}

impl From<&GhError> for CheckGhError {
    fn from(e: &GhError) -> Self {
        match e {
            GhError::GhMissing => Self::GhMissing,
            GhError::NotAuthenticated => Self::NotAuthenticated,
            GhError::RateLimited { .. } => Self::RateLimited,
            GhError::Network(_) => Self::Network,
            GhError::GraphQl(_) => Self::GraphQl,
            GhError::Parse(_) => Self::Parse,
            GhError::Forbidden(_) => Self::Forbidden,
        }
    }
}

/// Runs the gh-lane check over any client and maps errors to typed codes.
pub async fn check_with<C: GhClient>(c: &C) -> Result<GhStatus, CheckGhError> {
    run_check(c).await.map_err(|e| CheckGhError::from(&e))
}

/// Returns the gh status (installed, auth, user, scopes, rate limits).
#[tauri::command]
#[specta::specta]
pub async fn check_gh() -> Result<GhStatus, CheckGhError> {
    check_with(&RealGhClient).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gh::client::FixtureGhClient;
    use std::collections::HashMap;

    const SECRET: &str = "ghp_SECRET_TOKEN_stderr";

    #[test]
    fn every_gh_error_maps_to_a_typed_code_without_leaking() {
        let table = [
            (GhError::GhMissing, CheckGhError::GhMissing),
            (GhError::NotAuthenticated, CheckGhError::NotAuthenticated),
            (GhError::RateLimited { reset: 7 }, CheckGhError::RateLimited),
            (GhError::Network(SECRET.into()), CheckGhError::Network),
            (GhError::GraphQl(vec![SECRET.into()]), CheckGhError::GraphQl),
            (GhError::Parse(SECRET.into()), CheckGhError::Parse),
            (GhError::Forbidden(SECRET.into()), CheckGhError::Forbidden),
        ];
        for (err, want) in table {
            let got = CheckGhError::from(&err);
            assert_eq!(got, want, "{err:?}");
            let json = serde_json::to_string(&got).expect("serialize");
            assert!(!json.contains("SECRET"), "leak in {json}");
            assert!(!json.contains('7'), "leak in {json}");
        }
    }

    fn fixture(pairs: &[(&str, &str)]) -> FixtureGhClient {
        FixtureGhClient {
            files: pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect::<HashMap<_, _>>(),
        }
    }

    #[tokio::test]
    async fn check_with_returns_status_and_maps_failures() {
        let ok = fixture(&[
            ("auth_status", "  - Token scopes: 'read:org', 'repo'"),
            ("viewer", r#"{"login":"octo"}"#),
            (
                "rate_limit",
                r#"{"resources":{
                    "core":{"limit":5000,"remaining":4999,"reset":1},
                    "graphql":{"limit":5000,"remaining":4000,"reset":2},
                    "search":{"limit":30,"remaining":29,"reset":3}}}"#,
            ),
        ]);
        let st = check_with(&ok).await.expect("status");
        assert_eq!(st.user.as_deref(), Some("octo"));
        assert!(st.has_read_org);
        assert_eq!(st.rate_limits.len(), 3);

        let bad = fixture(&[("auth_status", "x"), ("viewer", "not json")]);
        assert_eq!(check_with(&bad).await, Err(CheckGhError::Parse));
    }

    #[test]
    fn command_is_registered_in_the_ipc_builder() {
        let path = std::env::temp_dir().join("octoloco-check-gh-registered.ts");
        crate::ipc_builder()
            .export(specta_typescript::Typescript::default(), &path)
            .expect("export");
        let ts = std::fs::read_to_string(&path).expect("read");
        assert!(ts.contains("checkGh"), "check_gh not registered");
        assert!(ts.contains("CheckGhError"));
    }
}
