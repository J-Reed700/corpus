//! Ports that cross features, bound on narrow dedicated adapter structs:
//! each adapter holds only the 1–6 concrete/port handles its port actually
//! uses, rather than implementing cross-feature traits on the whole `Container`.

use super::Container;
use crate::features::embedding::runtime::ActiveEmbedding;
use sourcework_core::application::ports::{
    EmbeddingModelLoadPort, EmbeddingPort, UnavailableEmbedding,
};
use sourcework_core::shared::error::Result;
use sourcework_runtime::persistence::Database;
use std::sync::{Arc, OnceLock};
use tracing::warn;

/// Embedding's load port, bound once the modules its loader reads from exist:
/// the services that embed are built along with those modules, so they are
/// given this.
#[derive(Default)]
pub(super) struct DeferredEmbeddingLoad(OnceLock<ActiveEmbedding>);

impl DeferredEmbeddingLoad {
    pub(super) fn bind(&self, active: ActiveEmbedding) {
        // Bound once, by the one constructor.
        let _ = self.0.set(active);
    }
}

#[async_trait::async_trait]
impl EmbeddingModelLoadPort for DeferredEmbeddingLoad {
    async fn get_or_load(&self) -> Result<Arc<dyn EmbeddingPort>> {
        match self.0.get() {
            Some(active) => active.get_or_load().await,
            None => Ok(Arc::new(UnavailableEmbedding::not_installed())),
        }
    }
}

/// The note-index sink's readiness gate, implemented over the embedding
/// runtime and its loader: the same single-flight load with retry cooldown
/// that `get_or_load_embedding` gives every other caller, then the shared
/// readiness check the `index_file` command applies.
pub(super) struct ActiveModelReadiness(pub(super) ActiveEmbedding);

#[async_trait::async_trait]
impl crate::features::indexing::note_index_sink::EmbeddingReadiness for ActiveModelReadiness {
    async fn ensure_ready(&self) -> Result<Arc<dyn EmbeddingPort>> {
        crate::features::indexing::commands::require_embedding_ready(self.0.get_or_load().await)
            .await
    }
}

/// The note-index sink's chunk-size preference, implemented over the
/// settings use case.
#[async_trait::async_trait]
impl crate::features::indexing::note_index_sink::ChunkSizePreference
    for crate::features::settings::use_cases::GetSettingsUseCase
{
    async fn chunk_size(&self) -> Result<u32> {
        self.execute()
            .await
            .map(|settings| settings.indexing.chunk_size)
    }
}

/// Narrow SQLite adapter for [`crate::features::daily_notes::ports::LinkedConversationArchive`].
///
/// Holds only the [`Database`] handle needed to read archived conversation
/// web source snapshots.
#[derive(Clone)]
pub(crate) struct SqliteLinkedConversationArchive {
    database: Database,
}

impl SqliteLinkedConversationArchive {
    pub(crate) fn new(database: Database) -> Self {
        Self { database }
    }
}

#[async_trait::async_trait]
impl crate::features::daily_notes::ports::LinkedConversationArchive
    for SqliteLinkedConversationArchive
{
    async fn archived_web_page(
        &self,
        conversation_id: &str,
        url: &str,
    ) -> Result<Option<crate::features::daily_notes::ports::ArchivedWebPage>> {
        let snapshot = crate::features::conversation::repository::ConversationRepository::new(
            self.database.clone(),
        )
        .conversation_web_source_snapshot(conversation_id.to_string(), url.to_string())
        .await?;
        // Field for field, so a field added to the archive fails to compile here.
        Ok(snapshot.map(|snapshot| {
            let crate::features::conversation::workspace_dto::ConversationWebSourceSnapshotDto {
                title,
                content,
                fetched_at,
                truncated,
            } = snapshot;
            crate::features::daily_notes::ports::ArchivedWebPage {
                title,
                content,
                fetched_at,
                truncated,
            }
        }))
    }
}

/// Narrow SQLite adapter for [`crate::features::conversation::chat::ports::SynthesisEntries`].
///
/// Holds only the [`Database`] handle needed to read passage references and
/// workspace notes (and hydrate archived web citations via
/// [`SqliteLinkedConversationArchive`]).
#[derive(Clone)]
pub(crate) struct SqliteSynthesisEntries {
    database: Database,
}

impl SqliteSynthesisEntries {
    pub(crate) fn new(database: Database) -> Self {
        Self { database }
    }
}

#[async_trait::async_trait]
impl crate::features::conversation::chat::ports::SynthesisEntries for SqliteSynthesisEntries {
    async fn references_created_since(
        &self,
        cutoff: &str,
    ) -> Result<Vec<sourcework_core::application::contracts::references::PassageReferenceRecord>>
    {
        crate::features::references::repository::PassageReferenceRepository::new(
            self.database.clone(),
        )
        .list_created_since(cutoff)
        .await
    }

    async fn notes_in_range(
        &self,
        start_date: &str,
        end_date: &str,
    ) -> Result<Vec<crate::features::conversation::chat::ports::StoredJournalPage>> {
        let rows = crate::infrastructure::persistence::repositories::workspace_notes::DailyNotesRepository::new(
            self.database.clone(),
        )
        .list_in_date_range(start_date, end_date)
        .await?;
        // Field for field, so a column added to the row fails to compile here.
        Ok(rows
            .into_iter()
            .map(|row| {
                let sourcework_core::application::contracts::notes::WorkspaceNoteRecord {
                    revision,
                    id,
                    title,
                    journal_id,
                    content,
                    linked_document_ids,
                    linked_conversation_ids,
                    highlights_json,
                    sticky_notes_json,
                    conversation_snapshots_json,
                    sources_json,
                    created_at,
                    updated_at,
                } = row;
                crate::features::conversation::chat::ports::StoredJournalPage {
                    revision,
                    id,
                    title,
                    journal_id,
                    content,
                    linked_document_ids,
                    linked_conversation_ids,
                    highlights_json,
                    sticky_notes_json,
                    conversation_snapshots_json,
                    sources_json,
                    created_at,
                    updated_at,
                }
            })
            .collect())
    }

    async fn hydrate_note(
        &self,
        page: crate::features::conversation::chat::ports::StoredJournalPage,
    ) -> Result<sourcework_core::application::contracts::notes::WorkspaceNoteDto> {
        let crate::features::conversation::chat::ports::StoredJournalPage {
            revision,
            id,
            title,
            journal_id,
            content,
            linked_document_ids,
            linked_conversation_ids,
            highlights_json,
            sticky_notes_json,
            conversation_snapshots_json,
            sources_json,
            created_at,
            updated_at,
        } = page;
        let row = sourcework_core::application::contracts::notes::WorkspaceNoteRecord {
            revision,
            id,
            title,
            journal_id,
            content,
            linked_document_ids,
            linked_conversation_ids,
            highlights_json,
            sticky_notes_json,
            conversation_snapshots_json,
            sources_json,
            created_at,
            updated_at,
        };
        let archive = SqliteLinkedConversationArchive::new(self.database.clone());
        crate::features::daily_notes::commands::hydrate_workspace_note(
            &crate::infrastructure::persistence::repositories::workspace_notes::DailyNotesRepository::new(
                self.database.clone(),
            ),
            &archive,
            row,
        )
        .await
    }
}

/// Narrow adapter for [`crate::features::daily_notes::ports::NoteProjection`],
/// holding only the [`crate::features::vault::writeback::VaultWriterHandle`].
#[derive(Clone)]
pub(crate) struct VaultNoteProjection {
    vault_writer: crate::features::vault::writeback::VaultWriterHandle,
}

impl VaultNoteProjection {
    pub(crate) fn new(vault_writer: crate::features::vault::writeback::VaultWriterHandle) -> Self {
        Self { vault_writer }
    }
}

impl crate::features::daily_notes::ports::NoteProjection for VaultNoteProjection {
    fn note_saved(&self) {
        crate::features::vault::writeback::spawn_sync_workspace_note(&self.vault_writer);
    }

    fn note_deleted(&self) {
        crate::features::vault::writeback::spawn_delete_workspace_note(&self.vault_writer);
    }
}

/// Narrow conversation-deletion adapter shared by [`ChatPolicy`](crate::features::conversation::chat::ports::ChatPolicy),
/// [`FolderThreads`](crate::features::explorer::folders::FolderThreads), and
/// [`ReviewThreads`](crate::features::git_review::service::ReviewThreads).
///
/// Holds only the concrete/port handles needed to cancel in-flight turns and
/// research jobs, delete attached documents, release chat pictures, delete the
/// conversation row, and sweep orphaned web snapshots across the tangent subtree.
#[derive(Clone)]
pub(crate) struct ChatThreadDeleter {
    database: Database,
    jobs: Arc<sourcework_runtime::jobs::JobRuntime>,
    research_waiters: Arc<crate::features::conversation::chat::ResearchWaiters>,
    turn_cancellation:
        Arc<crate::features::conversation::chat::cancellation::TurnCancellationRegistry>,
    document_scope: Arc<dyn sourcework_core::application::ports::document_scope::DocumentScopePort>,
    delete_document: Arc<crate::features::indexing::use_cases::DeleteDocumentUseCase>,
    chat_images: Arc<dyn sourcework_core::application::ports::ChatImagesPort>,
    conversation_service: Arc<dyn crate::features::conversation::ConversationServiceTrait>,
    web_page_snapshots: Arc<crate::features::web::snapshots::WebPageSnapshotService>,
}

impl ChatThreadDeleter {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        database: Database,
        jobs: Arc<sourcework_runtime::jobs::JobRuntime>,
        research_waiters: Arc<crate::features::conversation::chat::ResearchWaiters>,
        turn_cancellation: Arc<
            crate::features::conversation::chat::cancellation::TurnCancellationRegistry,
        >,
        document_scope: Arc<
            dyn sourcework_core::application::ports::document_scope::DocumentScopePort,
        >,
        delete_document: Arc<crate::features::indexing::use_cases::DeleteDocumentUseCase>,
        chat_images: Arc<dyn sourcework_core::application::ports::ChatImagesPort>,
        conversation_service: Arc<dyn crate::features::conversation::ConversationServiceTrait>,
        web_page_snapshots: Arc<crate::features::web::snapshots::WebPageSnapshotService>,
    ) -> Self {
        Self {
            database,
            jobs,
            research_waiters,
            turn_cancellation,
            document_scope,
            delete_document,
            chat_images,
            conversation_service,
            web_page_snapshots,
        }
    }

    /// Delete a conversation and every owned artifact across the conversation
    /// and its descendant tangent subtree (live deep-research jobs, in-flight
    /// turns, attachments, inline pictures, messages, and orphaned page
    /// snapshots).
    pub(crate) async fn delete_conversation(&self, conversation_id: &str) -> Result<()> {
        // Resolve the full tangent subtree before the parent row is deleted,
        // because ON DELETE CASCADE removes child tangent rows immediately.
        let subtree_ids = self.tangent_subtree_ids(conversation_id).await;

        for id in &subtree_ids {
            if let Err(error) =
                crate::features::conversation::chat::cancel_research_jobs_for_conversation(
                    &self.jobs,
                    &self.research_waiters,
                    id,
                )
                .await
            {
                warn!(%error, conversation_id = id.as_str(), "Could not cancel live research jobs for a deleted conversation");
            }

            // A turn already generating for this conversation (or a child tangent)
            // should not continue producing work after the user deletes it. Vector
            // indexing is a separate detached task; its final write checks the
            // source rows atomically.
            self.turn_cancellation.request_cancel(id, None);

            // A file attached to a chat exists only for that chat: deleting through
            // the document use case is what also drops its vectors and releases
            // its library blob. A failure is logged and does not block the delete
            // the user asked for: the startup sweep collects whatever is left.
            self.delete_attachments(id).await;
            // The pictures' files before the rows that name them go with the
            // conversation. A failure is logged and the delete goes ahead; the
            // delete records the files left, and the startup sweep removes them.
            if let Err(error) = self.chat_images.release_conversation(id).await {
                warn!(%error, conversation_id = id.as_str(), "Could not release a deleted conversation's pictures");
            }
        }

        self.conversation_service
            .delete_conversation(conversation_id)
            .await?;
        // Its snapshot rows went with it (cascade), recorded as let go of;
        // their files go now.
        self.web_page_snapshots
            .sweep_in_background("conversation deleted");

        Ok(())
    }

    /// Returns `conversation_id` and all descendant tangent conversation IDs.
    async fn tangent_subtree_ids(&self, conversation_id: &str) -> Vec<String> {
        let repo = crate::features::conversation::repository::ConversationRepository::new(
            self.database.clone(),
        );
        match repo.list_tangent_subtree_ids(conversation_id).await {
            Ok(ids) if !ids.is_empty() => ids,
            Ok(_) => vec![conversation_id.to_string()],
            Err(error) => {
                warn!(%error, conversation_id, "Could not list tangent subtree for deletion");
                vec![conversation_id.to_string()]
            }
        }
    }

    /// Delete every document this conversation owns.
    ///
    /// Never fails the caller: a document that resists deletion is worth a log
    /// line, not a conversation the user cannot remove.
    async fn delete_attachments(&self, conversation_id: &str) {
        let attachments = match self
            .document_scope
            .documents_owned_by_conversation(conversation_id)
            .await
        {
            Ok(ids) => ids,
            Err(error) => {
                warn!(%error, conversation_id, "Could not list this conversation's attachments");
                return;
            }
        };
        if attachments.is_empty() {
            return;
        }

        let mut deleted = 0usize;
        for document_id in &attachments {
            match self.delete_document.execute(document_id.clone()).await {
                Ok(_) => deleted += 1,
                Err(error) => {
                    warn!(%error, conversation_id, document_id, "Could not delete an attachment")
                }
            }
        }
        tracing::info!(
            conversation_id,
            owned = attachments.len(),
            deleted,
            "Deleted the conversation's attachments"
        );
    }
}

#[async_trait::async_trait]
impl crate::features::explorer::folders::FolderThreads for ChatThreadDeleter {
    async fn delete_thread(&self, conversation_id: &str) -> Result<()> {
        self.delete_conversation(conversation_id).await
    }
}

#[async_trait::async_trait]
impl crate::features::git_review::service::ReviewThreads for ChatThreadDeleter {
    async fn delete_thread(&self, conversation_id: &str) -> Result<()> {
        self.delete_conversation(conversation_id).await
    }
}

impl Container {
    /// Narrow [`SynthesisEntries`](crate::features::conversation::chat::ports::SynthesisEntries)
    /// adapter backed solely by the database handle.
    pub(crate) fn synthesis_entries(&self) -> SqliteSynthesisEntries {
        SqliteSynthesisEntries::new(self.database().clone())
    }

    /// Narrow [`LinkedConversationArchive`](crate::features::daily_notes::ports::LinkedConversationArchive)
    /// adapter backed solely by the database handle.
    pub(crate) fn linked_conversation_archive(&self) -> SqliteLinkedConversationArchive {
        SqliteLinkedConversationArchive::new(self.database().clone())
    }

    /// Narrow [`NoteProjection`](crate::features::daily_notes::ports::NoteProjection)
    /// adapter backed solely by the vault writer handle.
    pub(crate) fn note_projection(&self) -> VaultNoteProjection {
        VaultNoteProjection::new(self.vault_writer().clone())
    }

    /// Narrow conversation-deletion adapter implementing [`FolderThreads`](crate::features::explorer::folders::FolderThreads)
    /// and [`ReviewThreads`](crate::features::git_review::service::ReviewThreads).
    pub(crate) fn thread_deleter(&self) -> ChatThreadDeleter {
        ChatThreadDeleter::new(
            self.database().clone(),
            Arc::clone(self.jobs()),
            Arc::clone(&self.runtime().research_waiters),
            Arc::clone(&self.runtime().turn_cancellation),
            self.document_scope(),
            self.delete_document_use_case(),
            self.chat_images(),
            self.conversation_service(),
            self.web_page_snapshots(),
        )
    }
}
