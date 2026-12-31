//! A URL import's items: each page is fetched and ingested as one document.
use super::file_job::EmbeddingLoader;
use super::items::BatchItem;
use super::worker::{ItemImporter, ItemResult};
use crate::features::web::dto::IngestWebUrlRequestDto;
use crate::features::web::use_cases::IngestWebUrlUseCase;
use async_trait::async_trait;
use sourcework_core::shared::error::Result;
use sourcework_runtime::jobs::JobContext;
use std::sync::Arc;

pub(crate) struct UrlImporter {
    pub ingest: Arc<IngestWebUrlUseCase>,
    pub load_embedding: EmbeddingLoader,
}

#[async_trait]
impl ItemImporter for UrlImporter {
    async fn prepare(&self, _context: &JobContext) -> Result<()> {
        sourcework_core::application::ports::require_loaded_ready((self.load_embedding)().await)
            .await?;
        Ok(())
    }

    async fn import(&self, context: &JobContext, item: &BatchItem) -> Result<ItemResult> {
        // Held for this page, so the model is not unloaded as idle midway.
        // Without one the ingest says so.
        let _model = (self.load_embedding)().await;
        // A page fetch may take long; cancelling drops it at once.
        let ingested = context
            .until_cancelled(self.ingest.execute(IngestWebUrlRequestDto {
                url: item.target.clone(),
            }))
            .await;
        Ok(match ingested {
            None => ItemResult::Stopped,
            Some(Ok(response)) => ItemResult::Imported {
                document_id: response.document_id,
            },
            Some(Err(error)) => ItemResult::Failed {
                error: error.to_string(),
                document_id: None,
            },
        })
    }

    fn noun(&self) -> &'static str {
        "URL"
    }
}
