//! Storage for a document an importer chunked and embedded itself, such as a
//! web article.

use std::path::Path;

use async_trait::async_trait;

use crate::domain::value_objects::ContextualizedChunk;
use crate::shared::error::Result;

/// Result of storing a pre-chunked, pre-embedded document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredIngestedDocument {
    /// Persisted document identifier (existing row id on upsert conflict).
    pub document_id: String,
    /// Chunk IDs that existed for this document before replacement, so callers
    /// can evict stale vectors from the live index.
    pub replaced_chunk_ids: Vec<String>,
}

/// Stores a pre-chunked, pre-embedded document and reports its chunk rows.
#[async_trait]
pub trait IngestedDocumentStorePort: Send + Sync {
    /// Store the document with its contextualized chunks and their vectors,
    /// stamping the vectors with `model_identity`. Returns the document id.
    async fn store_document_with_context_for_model(
        &self,
        path: &Path,
        mime_type: &str,
        chunks: Vec<ContextualizedChunk>,
        embeddings: Vec<Vec<f32>>,
        model_identity: &str,
    ) -> Result<String>;

    /// Store the document with its contextualized chunks and vectors, returning
    /// both the persisted document id and any prior chunk ids replaced on upsert.
    async fn store_document_with_context_for_model_replacing(
        &self,
        path: &Path,
        mime_type: &str,
        chunks: Vec<ContextualizedChunk>,
        embeddings: Vec<Vec<f32>>,
        model_identity: &str,
    ) -> Result<StoredIngestedDocument> {
        let document_id = self
            .store_document_with_context_for_model(
                path,
                mime_type,
                chunks,
                embeddings,
                model_identity,
            )
            .await?;
        Ok(StoredIngestedDocument {
            document_id,
            replaced_chunk_ids: Vec::new(),
        })
    }

    /// The stored chunk ids of `document_id`, in chunk order.
    async fn chunk_ids_in_order(&self, document_id: &str) -> Result<Vec<String>>;
}
