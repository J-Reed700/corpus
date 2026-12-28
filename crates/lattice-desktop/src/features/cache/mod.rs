//! # Cache feature
//!
//! In-memory search query cache management. Tauri commands operate on search's
//! query cache, which the container holds — no use cases, no adapter.
//!
//! ## Public surface
//!
//! - `crate::features::cache::dto` — cache DTOs (CacheMetricsDto, etc.)
//! - `crate::features::cache::commands` — Tauri command handlers
//! - `crate::features::cache::plugin::init()` — Tauri plugin
//!
//! Model-related caches (`model_cache_adapter`, `model_catalog_cache`)
//! are part of the model_management feature, not this one.

pub mod commands;
pub mod dto;
pub mod plugin;
