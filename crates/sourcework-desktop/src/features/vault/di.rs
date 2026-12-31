//! Vault feature dependency injection.
//!
//! The write-back worker handle, the suppression registry and the rescan lock
//! are built in `Container::new`; the accessors over them belong to this
//! feature.

use crate::features::vault::writeback::VaultWriterHandle;
use crate::interfaces::di::Container;

/// Vault's registrar surface on `Container`.
impl Container {
    pub fn vault_writer(&self) -> &VaultWriterHandle {
        &self.services().vault_writer
    }
}
