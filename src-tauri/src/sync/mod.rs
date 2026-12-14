//! Sync: discovery over enabled orgs (S5, S6, S7), the detail loop (S2,
//! S11, S14), the closure sweep (S4) and the scheduler (S8, S10). Owned by
//! the sync lane.

pub mod detail;
#[cfg(test)]
mod detail_files_tests;
#[cfg(test)]
mod detail_test_support;
#[cfg(test)]
mod detail_tests;
pub mod discovery;
#[cfg(test)]
mod discovery_tests;
#[cfg(test)]
mod discovery_union_tests;
#[cfg(test)]
mod org_select_tests;
pub mod scheduler;
#[cfg(test)]
mod scheduler_tests;
pub mod scope;
pub mod sweep;
#[cfg(test)]
mod sweep_tests;
#[cfg(test)]
mod sync_org_tests;
#[cfg(test)]
mod tx_tests;
