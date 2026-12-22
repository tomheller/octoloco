//! The inbox: the pure `derive()` engine, the `pr_derived` recompute and
//! the inbox list/count queries. Owned by the inbox lane.

pub mod derive;
pub mod disposition;
pub mod mention;
pub mod query;
pub mod reminders;
pub mod session_plan;
pub mod snooze;
pub mod store;

#[cfg(test)]
mod derive_gaps_tests;
#[cfg(test)]
mod derive_props;
#[cfg(test)]
mod derive_table_tests;
#[cfg(test)]
mod derive_tests;
#[cfg(test)]
mod disposition_tests;
#[cfg(test)]
mod mention_store_tests;
#[cfg(test)]
mod mention_tests;
#[cfg(test)]
mod query_tests;
#[cfg(test)]
mod resurface_tests;
#[cfg(test)]
mod snooze_tests;
#[cfg(test)]
mod stale_tests;

pub use derive::{Bucket, Derived, Me, Reason, Role, derive};
pub use query::{InboxBucket, InboxCounts, InboxFilter, InboxItem, inbox_counts, inbox_list};
pub use snooze::wake_expired_snoozes;
pub use store::{recompute_derived, recompute_hook, recompute_hook_at};

#[cfg(test)]
#[path = "hide_drafts_tests.rs"]
mod hide_drafts_tests;
