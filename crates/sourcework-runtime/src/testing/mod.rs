//! SQLite test database fixtures for unit and integration tests.

pub mod sqlite;
pub use sourcework_core::shared::testing::query_counts;

#[cfg(test)]
mod query_counts_tests;
