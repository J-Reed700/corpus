//! The SQLite database, its units of work, the error they report, and
//! re-exported pure persistence formatting helpers from `sourcework-core`.

pub mod columns;
pub mod database;
pub mod earlier_migrations;
pub mod error;
pub mod maintenance;
pub mod transactions;
mod write_turns;

pub use database::{open_to_change, open_to_read, Database};
pub use error::{db_err, PersistenceError, PersistenceErrorKind};
pub use sourcework_core::shared::persistence::{
    bind_limit, embedding_encoding, page, sql_like, timestamps, Page,
};
pub use transactions::{ReadTx, Reading, WriteTx};

#[cfg(test)]
mod database_tests;
#[cfg(test)]
mod error_tests;
#[cfg(test)]
mod sql_like_tests;
#[cfg(test)]
mod transactions_tests;
