//! Re-export of [`sourcework_store::database`] setup helpers.

pub use sourcework_store::database::{
    open_existing_database_no_migrate, refuse_unsupported, setup_database,
};
