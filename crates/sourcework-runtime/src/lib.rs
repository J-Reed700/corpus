#![cfg_attr(test, allow(clippy::unwrap_used))]
#![cfg_attr(test, allow(clippy::expect_used))]
#![cfg_attr(test, allow(clippy::unwrap_in_result))]
#![cfg_attr(test, allow(clippy::indexing_slicing))]
#![cfg_attr(test, allow(clippy::string_slice))]
#![cfg_attr(test, allow(clippy::panic))]
#![deny(unsafe_code)]

//! Concrete runtime and persistence infrastructure for Sourcework.
//!
//! Separated from `sourcework-core` so pure domain and engine crates
//! (`sourcework-core`, `sourcework-audio`, `sourcework-git`, `sourcework-forge`,
//! `sourcework-hub`, `sourcework-mcp`) never transitively depend on `sqlx`,
//! `sysinfo`, `notify-debouncer-full`, `windows`, or OS process bindings.
//!
//! This crate intentionally does not depend on `reqwest`, `axum`, or `tauri`.

pub mod conversation_copies;
pub mod edits;
pub mod fs;
pub mod fs_watch;
pub mod jobs;
pub mod memory_admission;
pub mod persistence;
pub mod process;
pub mod runtime;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
