//! Application layer ports (interfaces).
//!
//! This module defines the port interfaces that infrastructure implementations
//! must satisfy. Ports follow the Hexagonal Architecture pattern, allowing
//! the application core to remain independent of infrastructure details.

pub mod ai;
pub mod chat;
pub mod review;
pub mod search;
pub mod storage;
pub mod system;
pub mod web;

pub use ai::{
    active_models, download_manager, embedding_index_binding, embedding_port, embedding_readiness,
    embedding_unavailable, llm_port, loaded_chat_model, loaded_embedding_model, model_catalog,
    model_file_inspector, model_storage, ocr_port, transcription_port,
};
pub use chat::{
    chat_images, conversation_context, conversation_copies, conversation_history_port,
    conversation_memory, conversation_names, conversation_repository, turn_source,
};
pub use review::{forge, git_repository, review_document, text_diff};
pub use search::{
    corpus, corpus_listeners, document_scope, hybrid_search, library_passages, query_interpreter,
    search_engines, summary_search, text_search_port, vector_search_port,
};
pub use storage::{
    backup_port, backup_scheduler_port, chunk_repository_port, content_addressed_storage_port,
    content_extraction_port, database_stats_port, document_repository_port,
    embedding_repository_port, favorites_port, file_library, file_storage_port, file_system_port,
    ingested_document_store, mention_repository_port, note_index_sink, recent_documents_port,
    repository_port, tag_service, workspace_notes,
};
pub use system::{
    activity, credentials_port, hub_spoke_trigger_port, metrics_port, settings_port,
    settings_reader, settings_side_effects_port, system_info, update_checker_port,
};
#[cfg(any(test, feature = "test-support"))]
pub use web::mock_web_service;
pub use web::{
    claim_review, reference_snapshots, source_finder, source_finding, source_trust, web_service,
};

pub use activity::{
    ActivityItem, ActivityProgress, ActivityResource, ActivitySource, ActivityState, ActivityTarget,
};
pub use backup_port::{BackupInfoData, BackupPort};
pub use backup_scheduler_port::BackupSchedulerPort;
pub use chat_images::{ChatImagesPort, CopiedMessage, ImageTurnScope};
pub use chunk_repository_port::ChunkRepositoryPort;
pub use claim_review::ClaimReviewStore;
pub use content_addressed_storage_port::{
    is_blob_hash, BlobLease, BlobLeases, BlobReferenceCheck, BlobRemoval,
    ContentAddressedStoragePort, ImportedBlob, NamedBlobAdoption, RetainReason,
};
pub use content_extraction_port::{ContentExtractionPort, ExtractedContentData};
pub use conversation_copies::ConversationCopies;
pub use conversation_history_port::ConversationHistoryPort;
pub use conversation_memory::{
    CommittedMemorySnapshot, ConversationMemoryPort, ConversationMemoryReadPort,
    MemoryCommitCandidate, MemoryCommitError, MemoryCommitPreconditions, RecallCandidate,
    RecallCandidates, ResolvedSpan, SourcePage, SourceReadLimits, SourceSpanRef, SummaryUpdate,
};
pub use corpus::{CorpusActionPort, CorpusBrowserPort, CorpusCatalogPort, CorpusSearchPort};
pub use corpus_listeners::{DocumentIndexObserver, SearchResultCachePort};
pub use credentials_port::CredentialsPort;
pub use database_stats_port::DatabaseStatsPort;
pub use document_repository_port::{
    DocumentLookup, DocumentMetadataCatalog, DocumentMetadataMutationPort,
    DocumentMetadataRepository, DocumentRepositoryPort,
};
pub use embedding_index_binding::EmbeddingIndexBinding;
pub use embedding_port::EmbeddingPort;
pub use embedding_readiness::{require_loaded_ready, require_ready};
pub use embedding_repository_port::EmbeddingRepositoryPort;
pub use embedding_unavailable::{EmbeddingUnavailable, UnavailableEmbedding};
pub use favorites_port::FavoritesRepositoryPort;
pub use file_storage_port::{FileMetadata, FileStoragePort};
pub use file_system_port::FileSystemPort;
pub use hub_spoke_trigger_port::{
    HubSpokeTriggerPort, MemoryRevisionForwardKind, NoopHubSpokeTrigger,
};
pub use ingested_document_store::IngestedDocumentStorePort;
pub use library_passages::{
    LibraryChunk, LibraryDocumentText, LibraryPassageHit, LibraryPassagesPort,
};
pub use llm_port::{
    BackendTelemetry, CacheLease, CompletionPort, LLMPort, ModelCapabilities, PromptCacheControl,
    TokenCounting, ToolDefinition,
};
pub use loaded_chat_model::LoadedChatModelPort;
pub use loaded_embedding_model::{EmbeddingModelLoadPort, LoadedEmbeddingModelPort};
pub use mention_repository_port::{
    DocumentMentionsReader, MentionBacklinkReader, MentionCreator, MentionData, MentionDeleter,
    MentionExtractor, MentionRepositoryPort, MentionSearchPort, MentionTypeReader, MentionUpdater,
    MentionWithContextData,
};
pub use metrics_port::{MetricsPort, MetricsSnapshotData};
#[cfg(any(test, feature = "test-support"))]
pub use mock_web_service::MockWebService;
#[cfg(any(test, feature = "test-support"))]
pub use model_catalog::MockModelCatalogPort;
pub use model_catalog::{ExternalModelMetadata, ModelCatalogPort};
pub use model_file_inspector::ModelFileInspector;
pub use model_storage::{DownloadedModel, ModelStoragePort};
pub use note_index_sink::NoteIndexSink;
pub use ocr_port::{NoopOcr, OcrError, OcrPort};
pub use recent_documents_port::RecentDocumentsRepositoryPort;
pub use reference_snapshots::{ReferenceSnapshot, ReferenceSnapshotPort};
pub use repository_port::RepositoryPort;
pub use review_document::{ReviewDocumentContent, ReviewDocumentPort};
pub use search_engines::{BM25SearchTrait, SearchServiceTrait};
pub use settings_port::merge_json_update;
#[cfg(any(test, feature = "test-support"))]
pub use settings_port::MockSettingsRepository;
pub use settings_port::SettingsRepositoryPort;
pub use settings_reader::SettingsReaderPort;
pub use settings_side_effects_port::{NoopSettingsSideEffects, SettingsSideEffectsPort};
pub use source_finder::{Budget, SourceFinder};
pub use source_finding::SourceFinding;
pub use source_trust::{SourceTrustStore, StoredJudgement};
pub use system_info::{
    AcceleratorProbe, ComputeType, GpuInfo, NoAcceleratorProbe, SystemInfo, SystemInfoPort,
};
pub use tag_service::{DocumentLockGuard, TagServiceTrait};
pub use text_search_port::TextSearchPort;
pub use transcription_port::{
    ActiveTranscriptionModel, Transcript, TranscriptSegment, TranscriptionPort,
};
pub use update_checker_port::{UpdateCheckerPort, UpdateInfoData};
pub use vector_search_port::{DenyFilteredVectorSearch, VectorSearchPort};
pub use web_service::WebServiceTrait;
pub use workspace_notes::WorkspaceNotesPort;

// Unified trait for document repository (combines generic + specific)
use crate::domain::entities::Document;

/// Unified document repository trait combining generic and specific interfaces.
///
/// This trait combines `RepositoryPort<Document>` (generic CRUD) with
/// `DocumentRepositoryPort` (document-specific operations) to enable
/// trait object usage without E0225 errors.
///
/// This is a marker trait - implementers must satisfy both parent traits.
pub trait DocumentRepository: RepositoryPort<Document> + DocumentRepositoryPort {
    // This is a marker trait - no additional methods needed.
    // Implementers must satisfy both parent traits.
}
