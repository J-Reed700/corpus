#![cfg_attr(test, allow(clippy::unwrap_used))]
#![cfg_attr(test, allow(clippy::expect_used))]
#![cfg_attr(test, allow(clippy::unwrap_in_result))]
#![cfg_attr(test, allow(clippy::indexing_slicing))]
#![cfg_attr(test, allow(clippy::string_slice))]
#![cfg_attr(test, allow(clippy::panic))]
#![deny(unsafe_code)]

pub mod cas;
pub mod chunk;
pub mod database;
pub mod document;
pub mod embedding;
pub mod former_names;
pub mod instance_lock;
pub mod mappers;
pub mod memory_folders;
pub mod memory_ledger;
pub mod memory_page;
pub mod moved_folders;
pub mod workspace;

pub use workspace::{file_intents, mentions, restored_notes, watched_files, workspace_notes};
