//! Sync: discovery over enabled orgs (S5, S6, S7). Owned by the sync lane.

pub mod discovery;
#[cfg(test)]
mod discovery_union_tests;
#[cfg(test)]
mod org_select_tests;
