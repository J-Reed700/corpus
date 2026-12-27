//! Unified edit pipeline for correcting existing content in place.

pub mod kind;
mod notices;
mod ops;
mod pipeline;
pub mod registry;
mod revision;
mod rules;
pub mod service;
mod store;
pub mod types;

#[cfg(test)]
mod fake;
#[cfg(test)]
mod marks_tests;
#[cfg(test)]
mod migration_tests;
#[cfg(test)]
mod notices_tests;
#[cfg(test)]
mod ops_tests;
#[cfg(test)]
mod pipeline_tests;
#[cfg(test)]
mod registry_tests;
#[cfg(test)]
mod revert_tests;
#[cfg(test)]
mod revision_tests;
#[cfg(test)]
mod types_tests;

pub use kind::*;
pub use registry::*;
pub use revision::revision_of;
pub use service::*;
pub use types::*;

/// Prunes one bounded batch of settled `content_edits` older than `cutoff_ms`
/// while preserving each entity's latest edit, recent/unsettled edits, and
/// active revert chains.
pub async fn prune_settled_batch(
    db: &crate::shared::persistence::Database,
    cutoff_ms: i64,
    batch_size: i64,
) -> crate::shared::error::Result<u64> {
    store::prune_settled_batch(db, cutoff_ms, batch_size).await
}
