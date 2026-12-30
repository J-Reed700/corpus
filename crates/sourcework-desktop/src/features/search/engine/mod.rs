//! Search engine facade re-exporting [`sourcework_chat::search::engine`] alongside
//! the desktop-specific `llama_reranker` sidecar adapter.

pub use sourcework_chat::search::engine::*;

pub mod llama_reranker;
