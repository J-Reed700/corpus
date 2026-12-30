//! Get Active Embedding Model Use Case
//!
//! Gets the currently active embedding model.

use sourcework_core::application::ports::active_models::ActiveModels;
use sourcework_core::domain::models::downloaded::DownloadedModel;
use sourcework_core::shared::error::Result;
use std::sync::Arc;

/// Use case for getting the active embedding model
pub struct GetActiveEmbeddingModelUseCase {
    active_models: Arc<dyn ActiveModels>,
}

impl GetActiveEmbeddingModelUseCase {
    pub fn new(active_models: Arc<dyn ActiveModels>) -> Self {
        Self { active_models }
    }

    /// Execute the use case
    pub async fn execute(&self) -> Result<Option<DownloadedModel>> {
        self.active_models.get_active_embedding_model().await
    }
}
