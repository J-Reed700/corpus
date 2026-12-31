//! SQLite database connection pooling, migrations, and lifecycle setup.

pub mod connection;
pub mod init;
pub mod migrate;
pub mod older_library;
pub mod safety_copy;
pub mod setup;

pub use connection::{
    move_database, open_to_change, open_to_read, reports_corruption, DatabaseConnection,
    DB_RECOVERY_TARGET,
};
pub use init::initialize_database;
pub use migrate::{latest_embedded_migration_version, run_migrations, run_migrations_reporting};
pub use setup::{open_existing_database_no_migrate, refuse_unsupported, setup_database};
