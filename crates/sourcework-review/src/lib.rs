#![cfg_attr(test, allow(clippy::unwrap_used))]
#![cfg_attr(test, allow(clippy::expect_used))]
#![cfg_attr(test, allow(clippy::unwrap_in_result))]
#![cfg_attr(test, allow(clippy::indexing_slicing))]
#![cfg_attr(test, allow(clippy::panic))]
#![cfg_attr(test, allow(clippy::string_slice))]
#![deny(unsafe_code)]

//! # Review (`sourcework-review`) engine
//!
//! Tauri-free Review engine: git, document, and folder comparison rounds,
//! diffs, interdiffs, discussions, reanchoring, kept working-tree blobs,
//! forge pull/merge request sync & publishing, AI review passes, chat turn
//! integration, and live repository watching.
//!
//! Reads repositories, code hosts, and documents exclusively through
//! `sourcework-core` ports (`GitOpenerPort`, `TextDiffPort`,
//! `ForgeRegistryPort`, `ReviewDocumentPort`); UI event emission is injected
//! via [`events::ReviewEvents`].

mod binding;
mod diff;
pub mod discussions;
pub mod events;
pub mod forge;
pub mod handoff;
mod kept;
pub mod pass;
mod prompt;
mod repository;
pub mod service;
mod session;
mod sources;
mod support;
mod tools;
pub mod turn;
mod watcher;

use diff::{cache as diff_cache, reanchor, unified};
use prompt::lens_prompts;
use repository::binding as binding_repository;
use support::{errors, fingerprint, globs, notes, references};

#[cfg(any(test, feature = "test-support"))]
#[allow(
    dead_code,
    unused_imports,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::unwrap_in_result,
    clippy::indexing_slicing,
    clippy::panic
)]
pub mod tests;
