//! # Search desktop shell facade
//!
//! Thin Tauri shell over [`sourcework_chat::search`]: Tauri command handlers
//! (`commands`, `plugin`), DI wiring (`di`), and desktop `llama_reranker`
//! sidecar integration (`engine::llama_reranker`).

pub use sourcework_chat::search::{
    enrichment_service, hyde, query_cache, reranker_setup, trait_def, use_cases,
};

#[cfg(test)]
pub use sourcework_chat::search::mocks;

pub mod commands;
pub mod di;
pub mod engine;
pub mod plugin;

#[cfg(test)]
mod desktop_tests;
