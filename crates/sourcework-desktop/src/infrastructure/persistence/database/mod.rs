//! Re-export of [`sourcework_store::database`] plus desktop schema/query tests.

pub use sourcework_store::database::{
    connection, init, initialize_database, latest_embedded_migration_version, migrate,
    open_to_change, open_to_read, run_migrations, run_migrations_reporting, DatabaseConnection,
    DB_RECOVERY_TARGET,
};

pub mod schema_validation;

#[cfg(test)]
mod query_tests;
