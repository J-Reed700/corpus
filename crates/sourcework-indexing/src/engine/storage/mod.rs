//! Index storage module for managing documents, chunks, and embeddings.
//!
//! This module provides a modular interface for storing and retrieving indexed
//! documents with their text chunks and vector embeddings.
//!
//! # Architecture
//!
//! The module is split into focused sub-modules:
//! - `types`: Data structures (DocumentRecord)
//! - `documents`: Document CRUD operations
//! - `chunks`: Text chunk and embedding storage
//! - `context`: Contextualized chunk storage
//! - `checksum`: File checksum utilities
//! - `stats`: Statistics queries

pub(crate) mod checksum;
mod chunks;
#[cfg(test)]
mod chunks_write_tests;
pub mod context;
mod documents;
mod stats;
mod types;

pub use types::DocumentRecord;

use crate::engine::chunker::TextChunk;
use crate::engine::error::Result;
use crate::IndexStorageTrait;
use async_trait::async_trait;
use sourcework_core::application::ports::{IngestedDocumentStorePort, StoredIngestedDocument};
use sourcework_core::domain::ports::article_archive::ArticleArchive;
use sourcework_core::domain::value_objects::ContextualizedChunk;
use sourcework_runtime::persistence::Database;
use std::path::Path;
use std::sync::Arc;

/// Main storage interface for indexed documents.
///
/// Provides methods for storing, retrieving, and managing documents
/// with their associated text chunks and embeddings.
pub struct IndexStorage {
    db: Database,
    archive: Arc<dyn ArticleArchive>,
}

impl IndexStorage {
    /// Create a new storage instance. Documents the archive holds are named
    /// by the titles it saved them under.
    pub fn new(db: Database, archive: Arc<dyn ArticleArchive>) -> Self {
        Self { db, archive }
    }

    // Document operations

    /// Store a document with text chunks and embeddings.
    pub async fn store_document(
        &self,
        path: &Path,
        mime_type: &str,
        chunks: Vec<TextChunk>,
        embeddings: Vec<Vec<f32>>,
    ) -> Result<String> {
        chunks::store_document(&self.db, path, mime_type, chunks, embeddings).await
    }

    /// Check if a document exists by path.
    pub async fn document_exists(&self, path: &Path) -> Result<bool> {
        documents::document_exists(&self.db, path).await
    }

    /// Get document record by path.
    pub async fn get_document_by_path(&self, path: &Path) -> Result<Option<DocumentRecord>> {
        documents::get_document_by_path(&self.db, path).await
    }

    /// Check if document needs reindexing.
    pub async fn needs_reindex(&self, path: &Path) -> Result<bool> {
        documents::needs_reindex(&self.db, path).await
    }

    /// Update document status.
    pub async fn mark_document_status(&self, path: &Path, status: &str) -> Result<()> {
        documents::mark_document_status(&self.db, path, status).await
    }

    /// Remove a document.
    pub async fn remove_document(&self, path: &Path) -> Result<()> {
        documents::remove_document(&self.db, path).await
    }

    // Statistics

    /// Get count of indexed documents.
    pub async fn get_indexed_count(&self) -> Result<i64> {
        stats::get_indexed_count(&self.db).await
    }

    /// Get total number of chunks.
    pub async fn get_total_chunks(&self) -> Result<i64> {
        stats::get_total_chunks(&self.db).await
    }

    // Contextualized storage

    /// Store document with contextualized chunks.
    pub async fn store_document_with_context(
        &self,
        path: &Path,
        mime_type: &str,
        chunks: Vec<ContextualizedChunk>,
        embeddings: Vec<Vec<f32>>,
    ) -> Result<String> {
        context::store_document_with_context(
            &self.db,
            self.archive.as_ref(),
            path,
            mime_type,
            chunks,
            embeddings,
        )
        .await
    }

    /// Store document with contextualized chunks under an explicit embedding
    /// model identity, also returning any prior chunk IDs replaced on upsert.
    pub async fn store_document_with_context_for_model_replacing(
        &self,
        path: &Path,
        mime_type: &str,
        chunks: Vec<ContextualizedChunk>,
        embeddings: Vec<Vec<f32>>,
        model_identity: &str,
    ) -> Result<StoredIngestedDocument> {
        context::store_document_with_context_for_model_replacing(
            &self.db,
            self.archive.as_ref(),
            path,
            mime_type,
            chunks,
            embeddings,
            model_identity,
        )
        .await
    }

    /// Store document with contextualized chunks under an explicit embedding model identity.
    pub async fn store_document_with_context_for_model(
        &self,
        path: &Path,
        mime_type: &str,
        chunks: Vec<ContextualizedChunk>,
        embeddings: Vec<Vec<f32>>,
        model_identity: &str,
    ) -> Result<String> {
        context::store_document_with_context_for_model(
            &self.db,
            self.archive.as_ref(),
            path,
            mime_type,
            chunks,
            embeddings,
            model_identity,
        )
        .await
    }
}

#[async_trait]
impl IndexStorageTrait for IndexStorage {
    async fn store_document(
        &self,
        path: &Path,
        mime_type: &str,
        chunks: Vec<TextChunk>,
        embeddings: Vec<Vec<f32>>,
    ) -> Result<String> {
        self.store_document(path, mime_type, chunks, embeddings)
            .await
    }

    async fn document_exists(&self, path: &Path) -> Result<bool> {
        self.document_exists(path).await
    }

    async fn get_document_by_path(&self, path: &Path) -> Result<Option<DocumentRecord>> {
        self.get_document_by_path(path).await
    }

    async fn needs_reindex(&self, path: &Path) -> Result<bool> {
        self.needs_reindex(path).await
    }

    async fn mark_document_status(&self, path: &Path, status: &str) -> Result<()> {
        self.mark_document_status(path, status).await
    }

    async fn remove_document(&self, path: &Path) -> Result<()> {
        self.remove_document(path).await
    }

    async fn get_indexed_count(&self) -> Result<i64> {
        self.get_indexed_count().await
    }

    async fn get_total_chunks(&self) -> Result<i64> {
        self.get_total_chunks().await
    }

    async fn chunk_ids_in_order(
        &self,
        document_id: &str,
    ) -> sourcework_core::shared::error::Result<Vec<String>> {
        let mut read = self.db.begin_read().await?;
        let ids = sqlx::query_scalar(
            "SELECT id FROM text_chunks WHERE document_id = ? ORDER BY chunk_index",
        )
        .bind(document_id)
        .fetch_all(&mut *read)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
        read.commit().await?;
        Ok(ids)
    }

    async fn store_document_with_context_for_model(
        &self,
        path: &Path,
        mime_type: &str,
        chunks: Vec<ContextualizedChunk>,
        embeddings: Vec<Vec<f32>>,
        model_identity: &str,
    ) -> Result<String> {
        IndexStorage::store_document_with_context_for_model(
            self,
            path,
            mime_type,
            chunks,
            embeddings,
            model_identity,
        )
        .await
    }

    async fn store_document_with_context(
        &self,
        path: &Path,
        mime_type: &str,
        chunks: Vec<ContextualizedChunk>,
        embeddings: Vec<Vec<f32>>,
    ) -> Result<String> {
        self.store_document_with_context(path, mime_type, chunks, embeddings)
            .await
    }
}

/// The two calls an importer that chunks and embeds its own text needs.
#[async_trait]
impl IngestedDocumentStorePort for IndexStorage {
    async fn store_document_with_context_for_model(
        &self,
        path: &Path,
        mime_type: &str,
        chunks: Vec<ContextualizedChunk>,
        embeddings: Vec<Vec<f32>>,
        model_identity: &str,
    ) -> sourcework_core::shared::error::Result<String> {
        <Self as IndexStorageTrait>::store_document_with_context_for_model(
            self,
            path,
            mime_type,
            chunks,
            embeddings,
            model_identity,
        )
        .await
    }

    async fn store_document_with_context_for_model_replacing(
        &self,
        path: &Path,
        mime_type: &str,
        chunks: Vec<ContextualizedChunk>,
        embeddings: Vec<Vec<f32>>,
        model_identity: &str,
    ) -> sourcework_core::shared::error::Result<StoredIngestedDocument> {
        IndexStorage::store_document_with_context_for_model_replacing(
            self,
            path,
            mime_type,
            chunks,
            embeddings,
            model_identity,
        )
        .await
    }

    async fn chunk_ids_in_order(
        &self,
        document_id: &str,
    ) -> sourcework_core::shared::error::Result<Vec<String>> {
        <Self as IndexStorageTrait>::chunk_ids_in_order(self, document_id).await
    }
}
