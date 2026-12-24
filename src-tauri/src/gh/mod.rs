//! gh integration: read-only by construction (see `allowlist`), except for a
//! submitted review (`review_write`).

pub mod accounts;
pub mod allowlist;
pub mod annotations;
pub mod check;
#[cfg(test)]
mod check_tests;
pub mod checks;
pub mod client;
#[cfg(test)]
mod client_tests;
pub mod closure;
#[cfg(test)]
mod closure_tests;
pub mod detail;
#[cfg(test)]
mod detail_files_tests;
#[cfg(test)]
mod detail_tests;
pub mod discovery;
#[cfg(test)]
mod discovery_tests;
pub mod error;
pub mod orgs;
#[cfg(test)]
mod orgs_tests;
#[cfg(test)]
mod rate_limit_tests;
pub mod repos;
pub mod review_write;
#[cfg(test)]
mod review_write_tests;
pub mod runner;
pub mod saml;
#[cfg(test)]
mod saml_tests;
#[cfg(test)]
mod teams_tests;
pub mod threads;
