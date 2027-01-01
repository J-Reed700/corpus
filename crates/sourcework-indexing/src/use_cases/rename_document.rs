//! # Rename Document Use Case
//!
//! Renames a document by updating its file_name field in the database.
//!
//! This use case orchestrates:
//! 1. Input validation (new_name is not empty, no invalid characters)
//! 2. Document existence verification
//! 3. File name update in document entity
//! 4. Persistence of updated document
//!
//! ## Note
//!
//! This operation only updates the database record. It does NOT rename
//! the actual file on disk. The file_name field is metadata for display
//! purposes, while file_path remains the source of truth for the actual file.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sourcework_core::application::ports::{DocumentMetadataRepository, SearchResultCachePort};
use sourcework_core::shared::error::{AppError, Result};

/// Request to rename a document.
///
/// Contains the document ID and the new name to apply.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenameDocumentRequestDto {
    /// ID of the document to rename
    pub document_id: String,

    /// New name for the document
    pub new_name: String,
}

/// Response from renaming a document.
///
/// Contains the rename status and confirmation message.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
pub struct RenameDocumentResponseDto {
    /// Rename status (e.g., "renamed", "not_found")
    pub status: String,

    /// Confirmation or error message
    pub message: String,

    /// The new name that was applied
    pub new_name: String,
}

/// Rename document use case.
///
/// Updates the display name (file_name field) of a document in the database.
/// This does NOT rename the actual file on disk - only the metadata.
///
/// ## Dependencies
///
/// - `DocumentRepositoryPort`: Manages document records
///
/// ## Business Rules
///
/// - Document must exist to be renamed
/// - New name cannot be empty or whitespace-only
/// - New name cannot contain path separator characters (/, \)
/// - New name should be reasonable length (1-255 characters)
/// - Operation is atomic - either succeeds or fails completely
///
/// ## Validation Rules
///
/// The new name is validated to ensure:
/// - Not empty after trimming whitespace
/// - Does not contain path separators (prevents path traversal)
/// - Length is between 1 and 255 characters
/// - Does not contain null bytes or other control characters
pub struct RenameDocumentUseCase {
    document_repo: Arc<dyn DocumentMetadataRepository>,
    /// Search results cached against the corpus, dropped once a document is
    /// renamed so cached results never keep serving the old display name.
    query_cache: Option<Arc<dyn SearchResultCachePort>>,
}

impl RenameDocumentUseCase {
    /// Create a new rename document use case.
    pub fn new(document_repo: Arc<dyn DocumentMetadataRepository>) -> Self {
        Self {
            document_repo,
            query_cache: None,
        }
    }

    /// Invalidate `cache` whenever a document is renamed.
    #[must_use]
    pub fn with_query_cache(mut self, cache: Arc<dyn SearchResultCachePort>) -> Self {
        self.query_cache = Some(cache);
        self
    }

    /// Execute document rename.
    ///
    /// # Errors
    ///
    /// Returns error if:
    /// - Document not found (AppError::NotFound)
    /// - New name is invalid (AppError::InvalidInput)
    /// - Document update fails (AppError::Database)
    pub async fn execute(
        &self,
        document_id: String,
        new_name: String,
    ) -> Result<RenameDocumentResponseDto> {
        // 1. Validate new_name
        let new_name = self.validate_name(&new_name)?;

        // 2. Find document by ID
        let document = self
            .document_repo
            .find_by_id(&document_id)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("Document not found: {}", document_id)))?;

        // 3. Store old name for response message
        let old_name = document.file_name().to_string();

        // 4. Apply the rename as a metadata-only update: a path that rebuilds the
        // aggregate and saves it would delete every chunk and embedding.
        //
        // The chunks' stored context prefix names the file, and their vectors and
        // FTS rows were built from it, so both keep the old name until the next
        // reindex. Refreshing them here would be a reindex without the extraction,
        // which this use case has no ports for.
        self.document_repo.rename(&document_id, &new_name).await?;

        if let Some(cache) = &self.query_cache {
            cache.invalidate_corpus();
        }

        // 6. Build success response
        Ok(RenameDocumentResponseDto {
            status: "renamed".to_string(),
            message: format!("Document renamed from '{}' to '{}'", old_name, new_name),
            new_name,
        })
    }

    /// Validate the new document name.
    ///
    /// # Errors
    ///
    /// Returns `AppError::InvalidInput` if:
    /// - Name is empty or whitespace-only
    /// - Name contains path separators (/, \)
    /// - Name exceeds 255 characters
    /// - Name contains null bytes or control characters
    fn validate_name(&self, name: &str) -> Result<String> {
        // Trim whitespace
        let trimmed = name.trim();

        if trimmed.is_empty() {
            return Err(AppError::InvalidInput(
                "Document name cannot be empty".to_string(),
            ));
        }

        if trimmed.len() > 255 {
            return Err(AppError::InvalidInput(
                "Document name cannot exceed 255 characters".to_string(),
            ));
        }

        // Check for path separators (security: prevent path traversal)
        if trimmed.contains('/') || trimmed.contains('\\') {
            return Err(AppError::InvalidInput(
                "Document name cannot contain path separators (/ or \\)".to_string(),
            ));
        }

        if trimmed.contains('\0') || trimmed.chars().any(|c| c.is_control()) {
            return Err(AppError::InvalidInput(
                "Document name cannot contain control characters".to_string(),
            ));
        }

        Ok(trimmed.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use sourcework_core::application::ports::{
        DocumentLookup, DocumentMetadataCatalog, DocumentMetadataMutationPort,
        DocumentRepositoryPort, RepositoryPort,
    };
    use sourcework_core::domain::entities::Document;
    use sourcework_core::domain::value_objects::Checksum;
    use sourcework_core::shared::persistence::Page;
    use sourcework_core::shared::types::ValidatedFilePath;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct StubDocRepo {
        doc: Document,
    }

    #[async_trait]
    impl RepositoryPort<Document> for StubDocRepo {
        async fn find_by_id(&self, id: &str) -> Result<Option<Document>> {
            if id == self.doc.id().as_str() {
                Ok(Some(self.doc.clone()))
            } else {
                Ok(None)
            }
        }
        async fn find_all(&self) -> Result<Vec<Document>> {
            Ok(vec![self.doc.clone()])
        }
        async fn save(&self, _entity: &Document) -> Result<()> {
            Ok(())
        }
        async fn save_batch(&self, _entities: &[Document]) -> Result<()> {
            Ok(())
        }
        async fn delete(&self, _id: &str) -> Result<()> {
            Ok(())
        }
        async fn delete_batch(&self, _ids: &[&str]) -> Result<()> {
            Ok(())
        }
        async fn count(&self) -> Result<usize> {
            Ok(1)
        }
        async fn exists(&self, id: &str) -> Result<bool> {
            Ok(id == self.doc.id().as_str())
        }
    }

    #[async_trait]
    impl DocumentLookup for StubDocRepo {
        async fn find_file_path_by_id(&self, _document_id: &str) -> Result<String> {
            Ok(self.doc.file_path().display().to_string())
        }
        async fn document_exists(&self, document_id: &str) -> Result<bool> {
            Ok(document_id == self.doc.id().as_str())
        }
        async fn find_id_by_path(&self, _file_path: &str) -> Result<Option<String>> {
            Ok(Some(self.doc.id().to_string()))
        }
    }

    #[async_trait]
    impl DocumentMetadataCatalog for StubDocRepo {
        async fn list_metadata(&self) -> Result<Vec<Document>> {
            Ok(vec![self.doc.clone()])
        }
    }

    #[async_trait]
    impl DocumentRepositoryPort for StubDocRepo {
        async fn delete(&self, _document_id: &str) -> Result<()> {
            Ok(())
        }
        async fn delete_and_release_blob(&self, _document_id: &str) -> Result<()> {
            Ok(())
        }
        async fn find_by_checksum(&self, _checksum: &Checksum) -> Result<Option<Document>> {
            Ok(None)
        }
        async fn count_documents(&self) -> Result<i64> {
            Ok(1)
        }
        async fn count_chunks(&self) -> Result<i64> {
            Ok(0)
        }
        async fn find_all_paginated(&self, _page: Page) -> Result<Vec<Document>> {
            Ok(vec![self.doc.clone()])
        }
    }

    #[async_trait]
    impl DocumentMetadataMutationPort for StubDocRepo {
        async fn record_accesses(&self, _document_ids: &[String]) -> Result<()> {
            Ok(())
        }
        async fn rename(&self, _id: &str, _new_name: &str) -> Result<()> {
            Ok(())
        }
    }

    struct SpyCache {
        invalidations: AtomicUsize,
    }

    impl SearchResultCachePort for SpyCache {
        fn invalidate_corpus(&self) {
            self.invalidations.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[tokio::test]
    async fn rename_invalidates_query_cache() {
        let doc = Document::new(
            ValidatedFilePath::new(PathBuf::from("/vault/old.md")).unwrap(),
            "old.md".to_string(),
            "text/markdown".to_string(),
            12,
            Checksum::new("a".repeat(64)).unwrap(),
        );
        let doc_id = doc.id().to_string();
        let cache = Arc::new(SpyCache {
            invalidations: AtomicUsize::new(0),
        });
        let use_case = RenameDocumentUseCase::new(Arc::new(StubDocRepo { doc }))
            .with_query_cache(Arc::clone(&cache) as Arc<dyn SearchResultCachePort>);

        let res = use_case
            .execute(doc_id, "new.md".to_string())
            .await
            .unwrap();
        assert_eq!(res.new_name, "new.md");
        assert_eq!(cache.invalidations.load(Ordering::SeqCst), 1);
    }
}
