//! Service trait definitions
//!
//! This module defines trait interfaces for dependency injection.

use async_trait::async_trait;
use sourcework_core::shared::error::Result;

/// Read-only tag lookups and counts.
#[async_trait]
pub trait TagReader: Send + Sync {
    /// Find tag by name (case-insensitive).
    async fn find_by_name(
        &self,
        name: &str,
    ) -> Result<Option<sourcework_core::domain::entities::Tag>>;

    /// Find tag by ID.
    async fn find_by_id(&self, id: &str) -> Result<Option<sourcework_core::domain::entities::Tag>>;

    /// Find all tags.
    async fn find_all(&self) -> Result<Vec<sourcework_core::domain::entities::Tag>>;

    /// Count total number of tags.
    async fn count(&self) -> Result<usize>;

    /// Check if tag exists by ID.
    async fn exists(&self, id: &str) -> Result<bool>;

    /// Get all tags with document counts.
    async fn get_all_with_counts(
        &self,
    ) -> Result<Vec<(sourcework_core::domain::entities::Tag, i64)>>;
}

/// Tag entity creation, update, and deletion mutations.
#[async_trait]
pub trait TagMutator: Send + Sync {
    /// Get or create a tag by name (case-insensitive).
    ///
    /// If a tag with the given name exists, it is returned. Otherwise, a new
    /// tag is created with the provided name and color.
    async fn get_or_create(
        &self,
        name: &str,
        color: Option<&str>,
    ) -> Result<sourcework_core::domain::entities::Tag>;

    /// Get or create tags in batch.
    async fn get_or_create_batch(
        &self,
        tag_names: Vec<String>,
    ) -> Result<Vec<sourcework_core::domain::entities::Tag>>;

    /// Save tag entity (insert or update).
    async fn save(&self, entity: &sourcework_core::domain::entities::Tag) -> Result<()>;

    /// Save multiple tag entities in a transaction.
    async fn save_batch(&self, entities: &[sourcework_core::domain::entities::Tag]) -> Result<()>;

    /// Update tag (name and/or color).
    async fn update(
        &self,
        tag_id: &str,
        name: Option<&str>,
        color: Option<&str>,
    ) -> Result<sourcework_core::domain::entities::Tag>;

    /// Delete tag by ID.
    async fn delete(&self, id: &str) -> Result<()>;

    /// Delete multiple tags by ID in a transaction.
    async fn delete_batch(&self, ids: &[&str]) -> Result<()>;
}

/// Document-to-tag association queries and mutations.
#[async_trait]
pub trait TagAssignmentStore: Send + Sync {
    /// Get all tags for a document.
    async fn get_tags_for_document(
        &self,
        document_id: &str,
    ) -> Result<Vec<sourcework_core::domain::entities::Tag>>;

    /// Get tags for multiple documents (optimized batch query).
    async fn get_tags_for_documents(
        &self,
        document_ids: &[String],
    ) -> Result<std::collections::HashMap<String, Vec<sourcework_core::domain::entities::Tag>>>;

    /// Add tag to document (idempotent).
    async fn add_tag_to_document(&self, document_id: &str, tag_id: &str) -> Result<()>;

    /// Remove tag from document.
    async fn remove_tag_from_document(&self, document_id: &str, tag_id: &str) -> Result<()>;

    /// Remove all tags from a document.
    async fn remove_all_tags_from_document(&self, document_id: &str) -> Result<()>;

    /// Find documents by tag ID.
    async fn find_documents_by_tag(&self, tag_id: &str) -> Result<Vec<String>>;

    /// Find documents by tag name (case-insensitive).
    async fn find_documents_by_tag_name(&self, tag_name: &str) -> Result<Vec<String>>;

    /// Add multiple tags to a document by tag names.
    ///
    /// Creates tags if they don't exist.
    async fn add_tags_to_document_by_names(
        &self,
        document_id: &str,
        tag_names: Vec<String>,
    ) -> Result<Vec<sourcework_core::domain::entities::Tag>>;

    /// Bulk add tags to multiple documents.
    async fn add_tags_to_documents_batch(
        &self,
        document_tags: Vec<(String, Vec<String>)>,
    ) -> Result<usize>;
}

/// Composite tag repository supertrait combining [`TagReader`], [`TagMutator`],
/// and [`TagAssignmentStore`].
pub trait TagRepositoryTrait: TagReader + TagMutator + TagAssignmentStore {}

impl<T> TagRepositoryTrait for T where T: TagReader + TagMutator + TagAssignmentStore {}
