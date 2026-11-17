//! Typed errors for everything that talks to `gh`.

use thiserror::Error;

#[derive(Debug, Clone, Error, PartialEq)]
pub enum GhError {
    #[error("gh is not installed")]
    GhMissing,
    #[error("gh is not authenticated")]
    NotAuthenticated,
    #[error("rate limited until {reset}")]
    RateLimited { reset: i64 },
    #[error("network error: {0}")]
    Network(String),
    #[error("graphql errors: {0:?}")]
    GraphQl(Vec<String>),
    #[error("parse error: {0}")]
    Parse(String),
    /// The allow-list refused the invocation; nothing was spawned.
    #[error("refused by read-only allow-list: {0}")]
    Forbidden(String),
}
