//! Chunking of extracted article text ahead of embedding and storage.

use super::WebIngestionService;
use sourcework_core::domain::value_objects::ContextualizedChunk;
use sourcework_core::shared::error::Result;

/// The one context prefix every web-article chunk carries.
const WEB_ARTICLE_CONTEXT_PREFIX: &str = "[Document: Web Article]\n\n";

impl WebIngestionService {
    /// Splits text losslessly within the loaded model's token budget, document
    /// prefix and special tokens included.
    ///
    /// # Errors
    ///
    /// - `AppError::TokenizationError` if tokenization fails
    pub(super) async fn chunk_text(&self, text: &str) -> Result<Vec<ContextualizedChunk>> {
        Ok(self
            .embedding_service
            .split_text(text, WEB_ARTICLE_CONTEXT_PREFIX)
            .await?
            .into_iter()
            .enumerate()
            .map(|(index, part)| ContextualizedChunk {
                original_content: part.text,
                context_prefix: WEB_ARTICLE_CONTEXT_PREFIX.into(),
                chunk_index: index,
                token_count: part.token_count,
                start_idx: part.start,
                end_idx: part.end,
            })
            .collect())
    }
}
