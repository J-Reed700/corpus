//! A chunk's text alongside the document context it is embedded with.
//!
//! The chunker produces these and every embedding service consumes them, so
//! the shape lives here rather than in either feature.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextualizedChunk {
    pub original_content: String,
    /// Goes in front of the text as it is, so it carries the blank line between
    /// the two.
    pub context_prefix: String,
    pub chunk_index: usize,
    pub token_count: usize,
    pub start_idx: usize,
    pub end_idx: usize,
}

impl ContextualizedChunk {
    /// What the chunk is embedded as. Only the parts are stored, so storage
    /// puts them together the same way.
    pub fn embedding_text(&self) -> String {
        format!("{}{}", self.context_prefix, self.original_content)
    }
}
