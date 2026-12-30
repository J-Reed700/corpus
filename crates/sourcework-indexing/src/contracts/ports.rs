//! Cross-boundary indexing ports and shared chunking policies.
//!
//! Defined here so the indexing engine, watched folders, and desktop command /
//! vault adapters share one contract without depending on `sourcework-desktop`.

use std::sync::Arc;

use async_trait::async_trait;

use crate::dto::{IndexFileRequestDto, IndexFileResponseDto};
use crate::use_cases::{DeleteDocumentUseCase, IndexFileUseCase};
use sourcework_core::application::ports::EmbeddingPort;
use sourcework_core::shared::error::Result;

/// Chunk size used when the user's indexing settings cannot be read.
pub const DEFAULT_CHUNK_TOKENS: usize = 800;

/// The chunk-size policy every index path applies to the user's setting: the
/// setting as given, never below one.
#[must_use]
pub fn chunk_tokens_for(chunk_size: u32) -> usize {
    (chunk_size as usize).max(1)
}

/// The embedding model must be loaded and ready before a file is indexed.
///
/// Deliberately a one-method port rather than a `Container`: the index path
/// only needs the readiness gate.
#[async_trait]
pub trait EmbeddingReadiness: Send + Sync {
    /// Load the active model if needed and verify it is ready. Keep the
    /// returned port while the file is indexed: a model no one holds can be
    /// unloaded as idle, and the pipeline checks it is the same one throughout.
    async fn ensure_ready(&self) -> Result<Arc<dyn EmbeddingPort>>;
}

/// The half of the indexing pipeline the single-file path drives: one file
/// in, document row and vectors out. Implemented by [`IndexFileUseCase`] so
/// every path runs the exact pipeline a user-initiated index runs.
#[async_trait]
pub trait FileIndexPipeline: Send + Sync {
    /// Run the full index pipeline for one file.
    async fn submit(&self, request: IndexFileRequestDto) -> Result<IndexFileResponseDto>;
}

#[async_trait]
impl FileIndexPipeline for IndexFileUseCase {
    async fn submit(&self, request: IndexFileRequestDto) -> Result<IndexFileResponseDto> {
        self.execute(request).await
    }
}

/// [`FileIndexPipeline`] for a run over a folder, which also meets files that
/// were indexed before and have changed since.
#[async_trait]
pub trait FolderIndexPipeline: FileIndexPipeline {
    /// Index the file as the new version of `document_id`; `None` when that
    /// document is gone, and nothing was imported.
    async fn submit_new_version(
        &self,
        document_id: &str,
        request: IndexFileRequestDto,
    ) -> Result<Option<IndexFileResponseDto>>;
}

#[async_trait]
impl FolderIndexPipeline for IndexFileUseCase {
    async fn submit_new_version(
        &self,
        document_id: &str,
        request: IndexFileRequestDto,
    ) -> Result<Option<IndexFileResponseDto>> {
        self.execute_new_version(document_id, request).await
    }
}

/// The ownership-aware half: drops a document row and its vectors, and
/// the file on disk only when Sourcework owns it. Implemented by
/// [`DeleteDocumentUseCase`].
#[async_trait]
pub trait NoteRemovalPipeline: Send + Sync {
    /// Delete the document with this id.
    async fn remove(&self, document_id: String) -> Result<()>;
}

#[async_trait]
impl NoteRemovalPipeline for DeleteDocumentUseCase {
    async fn remove(&self, document_id: String) -> Result<()> {
        self.execute(document_id).await.map(|_| ())
    }
}
