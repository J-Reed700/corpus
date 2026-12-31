//! Narrow desktop adapters for [`sourcework_hub_server`].
//!
//! Built at the composition root (`interfaces::di`) so `features::hub` never
//! clones `Container` into long-lived hub handles or crosses feature edges into
//! `features::embedding`, `features::search`, or `features::indexing`.

use super::Container;
use crate::features::embedding::runtime::ActiveEmbedding;
use crate::features::indexing::use_cases::ReindexDocumentUseCase;
use crate::features::search::engine::vector_search::runtime_index::RuntimeVectorIndex;
use crate::infrastructure::security::FileAccessConfig;
use async_trait::async_trait;
use sourcework_core::application::ports::{
    DenyFilteredVectorSearch, EmbeddingPort, VectorSearchPort,
};
use sourcework_core::shared::error::{is_about_the_file, Result};
use sourcework_core::shared::persistence::Database;
use sourcework_hub_server::blob_reader::AllowedPathPolicy;
use sourcework_hub_server::reindex_queue::ReindexRunner;
use sourcework_hub_server::repository::waiting_documents;
use std::path::Path;
use std::sync::Arc;

/// Defers loading the embedding model until a Hub search query runs, holding
/// only the narrow embedding/index handles instead of a cloned `Container`.
struct DesktopHubEmbedder {
    active_embedding: ActiveEmbedding,
    runtime_index: Arc<RuntimeVectorIndex>,
    vector_search: Arc<dyn VectorSearchPort>,
}

#[async_trait]
impl EmbeddingPort for DesktopHubEmbedder {
    async fn embed_single(&self, text: &str) -> Result<Vec<f32>> {
        self.active_embedding
            .get_or_load()
            .await?
            .embed_single(text)
            .await
    }

    async fn embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        self.active_embedding
            .get_or_load()
            .await?
            .embed_batch(texts)
            .await
    }

    async fn embed_query(&self, text: &str) -> Result<Vec<f32>> {
        self.active_embedding
            .get_or_load()
            .await?
            .embed_query(text)
            .await
    }

    fn model_identity(&self) -> String {
        self.runtime_index.identity().unwrap_or_default()
    }

    fn dimension(&self) -> usize {
        self.vector_search.dimension()
    }

    async fn is_ready(&self) -> Result<bool> {
        match self.active_embedding.get_or_load().await {
            Ok(model) => model.is_ready().await,
            Err(_) => Ok(false),
        }
    }
}

/// Runs adopted-document reindexing for the Hub using only the narrow
/// embedding loader, `ReindexDocumentUseCase`, and `Database` handles.
struct DesktopHubReindexRunner {
    active_embedding: ActiveEmbedding,
    reindex_document: Arc<ReindexDocumentUseCase>,
    database: Database,
}

#[async_trait]
impl ReindexRunner for DesktopHubReindexRunner {
    async fn reindex(&self, document_id: &str) -> Result<()> {
        // Held for the reindex, so the model is not unloaded as idle midway.
        let _model = self.active_embedding.get_or_load().await?;
        let indexed = self.reindex_document.execute(document_id.to_owned()).await;
        if let Err(error) = &indexed {
            if is_about_the_file(error) {
                if let Err(mark_error) =
                    waiting_documents::mark_failed(&self.database, document_id, error).await
                {
                    tracing::warn!(
                        document_id,
                        error = %mark_error,
                        "Could not record failed status for adopted hub document"
                    );
                }
            }
        }
        indexed.map(|_| ())
    }
}

/// Adapts desktop's dynamic [`FileAccessConfig`] to `sourcework-hub-server`'s
/// [`AllowedPathPolicy`].
struct FileAccessPathPolicy(Arc<FileAccessConfig>);

impl AllowedPathPolicy for FileAccessPathPolicy {
    fn is_allowed(&self, canonical_path: &Path) -> bool {
        self.0.validate_path(canonical_path).is_ok()
    }
}

impl Container {
    /// Narrow lazy [`EmbeddingPort`] for the in-app Memory Hub (retains no
    /// `Container` clone).
    pub fn hub_embedder(&self) -> Arc<dyn EmbeddingPort> {
        Arc::new(DesktopHubEmbedder {
            active_embedding: self.active_embedding(),
            runtime_index: self.search.runtime_index(),
            vector_search: Arc::clone(self.search.vector_search()),
        })
    }

    /// Narrow [`ReindexRunner`] for adopted Hub documents (retains no
    /// `Container` clone).
    pub fn hub_reindex_runner(&self) -> Arc<dyn ReindexRunner> {
        Arc::new(DesktopHubReindexRunner {
            active_embedding: self.active_embedding(),
            reindex_document: self.reindex_document_use_case(),
            database: self.database().clone(),
        })
    }

    /// Narrow [`DenyFilteredVectorSearch`] backed by the live runtime vector index.
    pub fn hub_vector_search(&self) -> Arc<dyn DenyFilteredVectorSearch> {
        self.search.runtime_index()
    }

    /// Narrow [`AllowedPathPolicy`] delegating to desktop's live
    /// [`FileAccessConfig`].
    pub fn hub_path_policy(&self) -> Arc<dyn AllowedPathPolicy> {
        Arc::new(FileAccessPathPolicy(Arc::clone(
            self.core.file_access_config(),
        )))
    }
}
