//! Stored judgement envelope for source provenance and trust persistence (§16).
//!
//! Persistence is implemented directly by `SqliteSourceTrustStore` in
//! `sourcework-learning`.
//! Design: docs/design/2026-10-18-source-provenance-and-trust.md §16, §17.

use crate::domain::provenance::JudgementKey;

/// A judgement as stored: its key, its value and what the call cost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredJudgement<T> {
    pub key: JudgementKey,
    pub value: T,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub assessed_at: i64,
}
