//! Content-addressed file storage for the Sourcework library.

mod cas_staging;
pub mod content_addressed_storage;

pub use content_addressed_storage::{ContentAddressedStorage, STALE_CAS_TMP_AGE};
