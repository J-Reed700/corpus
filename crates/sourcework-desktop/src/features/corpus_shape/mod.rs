//! # Corpus-shape feature
//!
//! Tauri shell for corpus-shape clustering. The Tauri-free engine (HDBSCAN
//! clustering, fingerprinting, LLM labeling, SQLite persistence, and
//! orchestration) lives in `sourcework_index::corpus_shape`.
//!
//! ## Public surface
//!
//! - `commands` — Tauri commands (`cluster_vault_run`, `list_clusters`) and `CorpusShapeState`
//! - `plugin::init()` — Tauri plugin registration
//!
//! ## Non-goals
//!
//! - Automatic filing / moving documents into clusters.
//! - A scheduled / background clustering job.
//! - UI surfaces.
//! - User-facing tuning controls.

pub mod commands;
pub mod plugin;

#[cfg(test)]
mod tests;
