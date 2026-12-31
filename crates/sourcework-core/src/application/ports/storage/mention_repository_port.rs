use crate::shared::error::AppError;
use crate::shared::persistence::Page;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MentionData {
    pub id: String,
    pub name: String,
    pub mention_type: String,
    pub metadata: Option<String>,
    pub created_at: String,
}

impl MentionData {
    pub fn id(&self) -> &str {
        &self.id
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MentionWithContextData {
    pub mention: MentionData,
    pub document_id: String,
    pub context: Option<String>,
    pub position: Option<i64>,
}

/// Creates or upserts mention entities.
#[async_trait]
pub trait MentionCreator: Send + Sync {
    async fn create_mention(
        &self,
        name: &str,
        mention_type: &str,
        metadata: Option<&str>,
    ) -> Result<MentionData, AppError>;
}

/// Resolves a mention by name and looks up documents referencing a mention (backlinks).
#[async_trait]
pub trait MentionBacklinkReader: Send + Sync {
    async fn find_mention_by_name(&self, name: &str) -> Result<Option<MentionData>, AppError>;

    async fn get_documents_with_mention(&self, mention_id: &str) -> Result<Vec<String>, AppError>;
}

/// Searches mentions by substring match.
#[async_trait]
pub trait MentionSearchPort: Send + Sync {
    /// Mentions whose name contains `query`, by name. An unlimited `page` returns every match.
    async fn search_mentions(&self, query: &str, page: Page) -> Result<Vec<MentionData>, AppError>;
}

/// Lists mentions filtered by type.
#[async_trait]
pub trait MentionTypeReader: Send + Sync {
    async fn get_mentions_by_type(&self, mention_type: &str) -> Result<Vec<MentionData>, AppError>;
}

/// Reads mentions and surrounding context extracted for a single document.
#[async_trait]
pub trait DocumentMentionsReader: Send + Sync {
    async fn get_mentions_for_document(
        &self,
        document_id: &str,
    ) -> Result<Vec<MentionWithContextData>, AppError>;
}

/// Extracts and persists mentions from document text.
#[async_trait]
pub trait MentionExtractor: Send + Sync {
    async fn extract_and_store_mentions(
        &self,
        document_id: &str,
        text: &str,
    ) -> Result<Vec<MentionWithContextData>, AppError>;
}

/// Updates mention metadata or type.
#[async_trait]
pub trait MentionUpdater: Send + Sync {
    async fn update_mention(
        &self,
        id: &str,
        mention_type: Option<&str>,
        metadata: Option<&str>,
    ) -> Result<MentionData, AppError>;
}

/// Deletes mention entities and their document associations.
#[async_trait]
pub trait MentionDeleter: Send + Sync {
    async fn delete_mention(&self, id: &str) -> Result<(), AppError>;
}

/// Composite mention repository supertrait for callers genuinely needing full
/// mention read/write access. Narrow use cases depend on the individual role
/// traits above.
pub trait MentionRepositoryPort:
    MentionCreator
    + MentionBacklinkReader
    + MentionSearchPort
    + MentionTypeReader
    + DocumentMentionsReader
    + MentionExtractor
    + MentionUpdater
    + MentionDeleter
{
}

impl<T> MentionRepositoryPort for T where
    T: MentionCreator
        + MentionBacklinkReader
        + MentionSearchPort
        + MentionTypeReader
        + DocumentMentionsReader
        + MentionExtractor
        + MentionUpdater
        + MentionDeleter
{
}
