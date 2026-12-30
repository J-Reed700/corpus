//! Desktop-coupled integration tests for `sourcework-indexing`.
//!
//! These exercise indexing flows against concrete desktop adapters
//! (`ContentAddressedStorage`, `WebArchiveService`, `MockDocumentRepository`,
//! standalone GGUF loaders).

mod context_archive_tests;
mod delete_document_tests;
mod embedding_input_live_tests;
mod index_file_tests;
mod library_gc_crash_tests;
mod library_gc_tests;
mod new_version_tests;
