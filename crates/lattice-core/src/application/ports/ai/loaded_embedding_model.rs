use std::sync::Arc;

use async_trait::async_trait;

use crate::application::ports::EmbeddingPort;
use crate::shared::error::Result;

/// Read-only access to the loaded embedding model; never initiates loading.
/// Absence allows consumers to use their existing degraded-mode policy.
pub trait LoadedEmbeddingModelPort: Send + Sync {
    fn current_model(&self) -> Option<Arc<dyn EmbeddingPort>>;
}

/// Loads the embedding model, sharing one load between callers, for a holder
/// that has to embed when none is loaded (it may have been unloaded as idle).
#[async_trait]
pub trait EmbeddingModelLoadPort: Send + Sync {
    /// The loaded model, loading it first if none is. With none installed, or
    /// after a failed load, a port that says so rather than an error. Keep the
    /// returned `Arc` for as long as the model must stay loaded.
    async fn get_or_load(&self) -> Result<Arc<dyn EmbeddingPort>>;
}
