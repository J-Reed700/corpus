//! Pure persistence formatting, pagination, and encoding helpers shared across
//! layers without depending on a database driver.
//!
//! Concrete SQLite pools, transactions, and `PersistenceError` live in
//! `sourcework-runtime::persistence`.

pub mod bind_limit;
pub mod embedding_encoding;
pub mod page;
pub mod sql_like;
pub mod timestamps;

pub use page::Page;

/// SQLite query used by read units to assert no rows were modified during a
/// read-only transaction. Shared here so test query counters in `sourcework-core`
/// exclude this bookkeeping query without depending on `sqlx`.
pub const CHANGED_ROWS: &str = "SELECT total_changes()";

#[cfg(test)]
mod page_tests;
