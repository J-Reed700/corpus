//! Dynamic embedding adapter implementing [`EmbeddingPort`].
//!
//! A call that embeds or splits runs on the loaded model, loading it first if
//! none is, so unloading an idle model costs its next caller only the load.
//! The other methods never load: they describe what is loaded now. With no
//! model installed, the unavailable adapter returns the model-not-installed
//! errors.

use std::sync::Arc;

use async_trait::async_trait;

use sourcework_core::application::ports::{
    EmbeddingModelLoadPort, EmbeddingPort, LoadedEmbeddingModelPort,
};
use sourcework_core::domain::models::embedding_defaults::DEFAULT_EMBEDDING_DIM;
use sourcework_core::shared::error::AppError;

pub struct DynamicEmbedding {
    provider: Arc<dyn LoadedEmbeddingModelPort>,
    loader: Arc<dyn EmbeddingModelLoadPort>,
}

impl DynamicEmbedding {
    pub fn new(
        provider: Arc<dyn LoadedEmbeddingModelPort>,
        loader: Arc<dyn EmbeddingModelLoadPort>,
    ) -> Self {
        Self { provider, loader }
    }

    /// The model a call runs on. With none installed, or after a failed load,
    /// a port that answers every embedding with the reason. The caller holds
    /// it for the call, so the idle reaper leaves it alone.
    async fn model(&self) -> sourcework_core::shared::error::Result<Arc<dyn EmbeddingPort>> {
        match self.provider.current_model() {
            Some(model) if model.load_failure().is_none() => Ok(model),
            // Nothing loaded, or the last load failed: the loader keeps the
            // single flight and the delay after a failure.
            _ => self.loader.get_or_load().await,
        }
    }

    /// [`Self::model`] for splitting, which the port standing in for a missing
    /// model would "do" by handing the text back.
    async fn splitter(&self) -> sourcework_core::shared::error::Result<Arc<dyn EmbeddingPort>> {
        if let Some(model) = self.provider.current_model() {
            if model.load_failure().is_none() {
                return Ok(model);
            }
        }
        let model = self.loader.get_or_load().await?;
        if let Some(error) = model.load_failure() {
            return Err(error);
        }
        if !model.is_ready().await? {
            return Err(AppError::AiModelsNotInstalled(
                "Load an embedding model before indexing".into(),
            ));
        }
        Ok(model)
    }
}

#[async_trait]
impl EmbeddingPort for DynamicEmbedding {
    async fn embed_single(&self, text: &str) -> sourcework_core::shared::error::Result<Vec<f32>> {
        self.model().await?.embed_single(text).await
    }

    async fn embed_query(&self, text: &str) -> sourcework_core::shared::error::Result<Vec<f32>> {
        self.model().await?.embed_query(text).await
    }

    async fn embed_batch(
        &self,
        texts: &[String],
    ) -> sourcework_core::shared::error::Result<Vec<Vec<f32>>> {
        self.model().await?.embed_batch(texts).await
    }

    fn dimension(&self) -> usize {
        self.provider
            .current_model()
            .map(|m| m.dimension())
            .unwrap_or(DEFAULT_EMBEDDING_DIM)
    }

    fn model_identity(&self) -> String {
        self.provider
            .current_model()
            .map(|m| m.model_identity())
            .unwrap_or_else(|| "unavailable".into())
    }

    async fn split_text(
        &self,
        text: &str,
        prefix: &str,
    ) -> sourcework_core::shared::error::Result<
        Vec<sourcework_core::application::ports::embedding_port::EmbeddingTextChunk>,
    > {
        self.splitter().await?.split_text(text, prefix).await
    }

    async fn window_parts(
        &self,
        text: &str,
    ) -> sourcework_core::shared::error::Result<
        Vec<sourcework_core::application::ports::embedding_port::EmbeddingTextChunk>,
    > {
        self.splitter().await?.window_parts(text).await
    }

    fn load_failure(&self) -> Option<sourcework_core::shared::error::AppError> {
        self.provider.current_model()?.load_failure()
    }

    async fn is_ready(&self) -> sourcework_core::shared::error::Result<bool> {
        match self.provider.current_model() {
            Some(inner) => inner.is_ready().await,
            None => Ok(false),
        }
    }
}
