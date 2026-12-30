// Production code denies these lints in the workspace manifest. Tests may use
// panics and unwraps as assertion failure signals.
#![cfg_attr(test, allow(clippy::unwrap_used))]
#![cfg_attr(test, allow(clippy::expect_used))]
#![cfg_attr(test, allow(clippy::unwrap_in_result))]
#![cfg_attr(test, allow(clippy::indexing_slicing))]
#![cfg_attr(test, allow(clippy::string_slice))]
#![cfg_attr(test, allow(clippy::panic))]
#![deny(unsafe_code)]

//! # Sourcework Indexing
//!
//! Document indexing pipeline, content extraction (PDF, DOCX, ODT, PPTX, XLSX,
//! HTML, plain text, audio delegation), semantic chunking, metadata extraction,
//! watched folders, library garbage collection, and vision OCR.
//!
//! This crate has **zero Tauri dependency**. Thin Tauri commands, DI wiring,
//! and the vault note sink live in `sourcework-desktop`.

pub mod activity;
pub mod contracts;
pub mod dto;
pub mod engine;
pub mod extraction;
pub mod library;
pub mod library_owner;
pub mod ocr;
pub mod use_cases;
pub mod watched_folders;

#[cfg(any(test, feature = "test-support"))]
pub use contracts::mocks;
pub use contracts::{ports, trait_def};
pub use extraction::{content_extraction_adapter, metadata_extraction};
pub use library::{folder_files, library_gc, mapper};

pub use content_extraction_adapter::ContentExtractionAdapter;
pub use library_gc::{LibraryGc, SweepReport};
pub use trait_def::IndexStorageTrait;
