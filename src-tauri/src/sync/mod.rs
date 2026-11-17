//! Sync: discovery over enabled orgs (S5, S6, S7) and the scheduler (S8,
//! S10). Owned by the sync lane.

pub mod discovery;
#[cfg(test)]
mod discovery_union_tests;
#[cfg(test)]
mod org_select_tests;
pub mod scheduler;
#[cfg(test)]
mod scheduler_tests;
#[cfg(test)]
mod sync_org_tests;
