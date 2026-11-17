//! gh integration: read-only by construction (see `allowlist`).

pub mod allowlist;
pub mod check;
pub mod client;
pub mod discovery;
#[cfg(test)]
mod discovery_tests;
pub mod error;
#[cfg(test)]
mod rate_limit_tests;
pub mod runner;
