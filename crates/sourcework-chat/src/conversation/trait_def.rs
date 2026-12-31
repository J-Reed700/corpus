//! Service trait definitions for dependency injection.

use async_trait::async_trait;
use sourcework_core::domain::conversation::DocumentReference;
use sourcework_core::shared::error::Result;

/// Creates new conversations.
#[async_trait]
pub trait ConversationCreator: Send + Sync {
    /// Creates a conversation; it follows the Settings default model.
    ///
    /// # Errors
    /// - `AppError::InvalidInput` if the title is empty
    /// - `AppError::Database` if database insert fails
    async fn create_conversation(
        &self,
        title: String,
        system_prompt: Option<String>,
    ) -> Result<sourcework_core::domain::conversation::Conversation>;
}

/// Conversation lifecycle queries and mutations (read, list, rename, prompt,
/// prune, delete).
#[async_trait]
pub trait ConversationLifecycle: Send + Sync {
    /// A conversation with all its messages and document references, or `None`.
    ///
    /// # Errors
    /// - `AppError::Database` if database query fails
    async fn get_conversation(
        &self,
        id: &str,
    ) -> Result<Option<sourcework_core::domain::conversation::ConversationAggregate>>;

    /// Conversations, most recently updated first, without messages.
    ///
    /// # Errors
    /// - `AppError::Database` if database query fails
    async fn list_conversations(
        &self,
        limit: Option<i64>,
        offset: Option<i64>,
    ) -> Result<Vec<sourcework_core::domain::conversation::Conversation>>;

    /// Deletes a conversation; its messages and document references cascade.
    ///
    /// # Errors
    /// - `AppError::NotFound` if conversation doesn't exist
    /// - `AppError::Database` if deletion fails
    async fn delete_conversation(&self, id: &str) -> Result<()>;

    /// Renames a conversation.
    ///
    /// # Errors
    /// - `AppError::NotFound` if conversation doesn't exist
    /// - `AppError::InvalidInput` if new_title is empty
    /// - `AppError::Database` if update fails
    async fn rename_conversation(&self, id: &str, new_title: String) -> Result<()>;

    /// Sets a conversation's system prompt, or removes it with `None`.
    ///
    /// # Errors
    /// - `AppError::NotFound` if conversation doesn't exist
    /// - `AppError::Database` if update fails
    async fn update_system_prompt(&self, id: &str, system_prompt: Option<String>) -> Result<()>;

    /// Removes the oldest messages until the total is within `max_tokens`, always
    /// keeping the last message.
    ///
    /// # Errors
    /// - `AppError::NotFound` if conversation doesn't exist
    /// - `AppError::InvalidInput` if max_tokens is <= 0
    /// - `AppError::Database` if deletion or update fails
    async fn prune_conversation_to_limit(
        &self,
        conversation_id: &str,
        max_tokens: i64,
    ) -> Result<()>;
}

/// Message append, status transitions, and metadata patching.
#[async_trait]
pub trait ConversationMessageStore: Send + Sync {
    /// Adds a user message.
    ///
    /// # Errors
    /// - `AppError::NotFound` if conversation doesn't exist
    /// - `AppError::InvalidInput` if content is empty
    /// - `AppError::Database` if insert fails
    async fn add_user_message(
        &self,
        conversation_id: &str,
        content: String,
        tokens: i64,
    ) -> Result<sourcework_core::domain::conversation::ConversationMessage>;

    /// Adds an assistant message.
    ///
    /// # Errors
    /// - `AppError::NotFound` if conversation doesn't exist
    /// - `AppError::InvalidInput` if content is empty
    /// - `AppError::Database` if insert fails
    async fn add_assistant_message(
        &self,
        conversation_id: &str,
        content: String,
        tokens: i64,
    ) -> Result<sourcework_core::domain::conversation::ConversationMessage>;

    /// Adds an assistant message with optional JSON metadata (e.g. serialized
    /// sources).
    ///
    /// # Errors
    /// - `AppError::NotFound` if conversation doesn't exist
    /// - `AppError::InvalidInput` if content is empty
    /// - `AppError::Database` if insert fails
    async fn add_assistant_message_with_metadata(
        &self,
        conversation_id: &str,
        content: String,
        tokens: i64,
        metadata: Option<String>,
    ) -> Result<sourcework_core::domain::conversation::ConversationMessage>;

    /// Adds a message with a status (`pending`, `completed` or `failed`), for
    /// two-phase commit.
    ///
    /// # Errors
    /// - `AppError::NotFound` if conversation doesn't exist
    /// - `AppError::InvalidInput` if content is empty
    /// - `AppError::Database` if insert fails
    async fn add_message_with_status(
        &self,
        conversation_id: &str,
        role: sourcework_core::domain::conversation::MessageRole,
        content: String,
        tokens: i64,
        status: String,
    ) -> Result<sourcework_core::domain::conversation::ConversationMessage>;

    /// Add a message with a specific status and a metadata payload.
    async fn add_message_with_metadata(
        &self,
        conversation_id: &str,
        role: sourcework_core::domain::conversation::MessageRole,
        content: String,
        tokens: i64,
        status: String,
        metadata: Option<String>,
    ) -> Result<sourcework_core::domain::conversation::ConversationMessage>;

    /// Updates a message's status, for two-phase commit.
    ///
    /// # Errors
    /// - `AppError::NotFound` if message doesn't exist
    /// - `AppError::Database` if update fails
    async fn update_message_status(&self, message_id: &str, status: String) -> Result<()>;

    /// Set top-level keys of a persisted message's metadata, keeping the rest.
    async fn set_message_metadata_fields(
        &self,
        message_id: &str,
        fields: Vec<(String, serde_json::Value)>,
    ) -> Result<()>;
}

/// Atomic two-phase turn commit and failure transitions.
#[async_trait]
pub trait ConversationTurnStore: Send + Sync {
    async fn fail_pending_turn(&self, user_message_id: &str) -> Result<()>;

    /// Persist both sides of a successfully completed turn as one operation.
    async fn complete_turn(
        &self,
        conversation_id: &str,
        user_message_id: &str,
        content: String,
        tokens: i64,
        metadata: Option<String>,
    ) -> Result<sourcework_core::domain::conversation::ConversationMessage>;
}

/// Document-reference attachment to a conversation's context.
#[async_trait]
pub trait ConversationReferenceStore: Send + Sync {
    /// Adds a document reference to the conversation's context. A passage already
    /// there moves to now.
    ///
    /// # Errors
    /// - `AppError::NotFound` if the document is not in the library
    /// - `AppError::Database` if insert fails
    async fn add_document_reference(
        &self,
        conversation_id: &str,
        document_id: String,
        chunk_id: Option<String>,
        relevance_score: Option<f32>,
    ) -> Result<()>;

    /// Adds the references a turn found, all at once. Returns how many were
    /// added: a document no longer in the library is left out.
    ///
    /// # Errors
    /// - `AppError::Database` if the insert fails; then none is added
    async fn add_document_references(
        &self,
        conversation_id: &str,
        references: &[DocumentReference],
    ) -> Result<u64>;
}

/// Composite conversation service supertrait for workflows needing full
/// conversation CRUD, messaging, turn commit, and document references.
pub trait ConversationServiceTrait:
    ConversationCreator
    + ConversationLifecycle
    + ConversationMessageStore
    + ConversationTurnStore
    + ConversationReferenceStore
{
}

impl<T> ConversationServiceTrait for T where
    T: ConversationCreator
        + ConversationLifecycle
        + ConversationMessageStore
        + ConversationTurnStore
        + ConversationReferenceStore
{
}
