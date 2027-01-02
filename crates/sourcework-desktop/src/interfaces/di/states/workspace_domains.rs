//! Narrow per-feature Tauri `State` structs for workspace, search, indexing,
//! hub, review, explorer, daily notes, memory, web, and shared IPC command
//! domains. Zero `Container` fields.

use std::path::PathBuf;
use std::sync::Arc;

use crate::features::conversation::ConversationServiceTrait;
use crate::features::embedding::runtime::ActiveEmbedding;
use crate::features::explorer::index::manager::FolderIndexManager;
use crate::features::git_review::service::GitReviewService;
use crate::features::indexing::engine::IndexingState;
use crate::features::indexing::use_cases::{
    DeleteDocumentUseCase, IndexDirectoryUseCase, IndexFileUseCase, IndexRuns,
    ReindexDocumentUseCase, RenameDocumentUseCase,
};
use crate::features::llm::use_cases::DownloadModelUseCase;
use crate::features::model_management::recommend::MachineProfileProbe;
use crate::features::search::engine::llama_reranker::LlamaReranker;
use crate::features::search::engine::vector_search::runtime_index::RuntimeVectorIndex;
use crate::features::search::query_cache::QueryCache;
use crate::features::search::trait_def::SearchEnrichmentServiceTrait;
use crate::features::search::use_cases::{HybridSearchUseCase, SemanticSearchUseCase};
use crate::features::settings::use_cases::GetSettingsUseCase;
use crate::features::web::images::ChatImageService;
use crate::features::web::services::web::WebService;
use crate::features::web::snapshots::WebPageSnapshotService;
use crate::features::web::traits::ArticleExtractorServiceTrait;
use crate::features::web::use_cases::{GetUrlPreviewUseCase, IngestWebUrlUseCase};
use crate::features::web::WebArchiveServiceTrait;
use crate::infrastructure::observability::metrics::Metrics;
use crate::infrastructure::security::{FileAccessConfig, SecurityContext};
use crate::interfaces::di::chat_runtime::DesktopChatModels;
use crate::interfaces::di::container::port_bindings::{
    ChatThreadDeleter, SqliteLinkedConversationArchive, VaultNoteProjection,
};
use crate::interfaces::di::saved_memory::SavedMemoryIndexer;
use crate::interfaces::di::Container;
use sourcework_core::application::ports::document_scope::DocumentScopePort;
use sourcework_core::application::ports::download_manager::DownloadManager;
use sourcework_core::application::ports::hybrid_search::HybridSearchFactory;
use sourcework_core::application::ports::llm_port::{ModelRequirements, PinnedModel};
use sourcework_core::application::ports::{
    ChunkRepositoryPort, CredentialsPort, DenyFilteredVectorSearch, DocumentMetadataMutationPort,
    DocumentRepository, EmbeddingPort, HubSpokeTriggerPort, NamedBlobAdoption, SearchServiceTrait,
    SettingsRepositoryPort, TagServiceTrait,
};
use sourcework_core::domain::repositories::DownloadedModelRepository;
use sourcework_core::shared::error::Result;
use sourcework_core::shared::runtime::background::BackgroundTasks;
use sourcework_hub_server::blob_reader::AllowedPathPolicy;
use sourcework_hub_server::mount::{HubConfig, HubHandle, HubMountDeps};
use sourcework_hub_server::reindex_queue::ReindexRunner;
use sourcework_runtime::jobs::JobRuntime;
use sourcework_runtime::persistence::Database;

/// Narrow state for the `daily_notes` plugin and commands.
#[derive(Clone)]
pub struct DailyNotesState {
    pub database: Database,
    archive: SqliteLinkedConversationArchive,
    projection: VaultNoteProjection,
}

impl DailyNotesState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            database: container.database().clone(),
            archive: container.linked_conversation_archive(),
            projection: container.note_projection(),
        }
    }

    pub fn archive(&self) -> &dyn crate::features::daily_notes::ports::LinkedConversationArchive {
        &self.archive
    }

    pub fn projection(&self) -> &dyn crate::features::daily_notes::ports::NoteProjection {
        &self.projection
    }
}

/// Narrow state for the `explorer` plugin.
#[derive(Clone)]
pub struct ExplorerState {
    pub database: Database,
    pub data_dir: PathBuf,
    pub folder_index: Option<Arc<FolderIndexManager>>,
    pub git_review: Arc<GitReviewService>,
    pub jobs: Arc<JobRuntime>,
    /// Counts the folder searches asked for, so one still walking knows a
    /// newer one took its place.
    pub searches: Arc<std::sync::atomic::AtomicU64>,
    thread_deleter: ChatThreadDeleter,
}

impl ExplorerState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            database: container.database().clone(),
            data_dir: container.core.data_dir().to_path_buf(),
            folder_index: container.folder_index().cloned(),
            git_review: Arc::clone(container.git_review()),
            jobs: Arc::clone(container.jobs()),
            searches: Arc::default(),
            thread_deleter: container.thread_deleter(),
        }
    }

    pub fn folder_threads(&self) -> &dyn crate::features::explorer::folders::FolderThreads {
        &self.thread_deleter
    }
}

/// Narrow state for the `git_review` plugin.
#[derive(Clone)]
pub struct GitReviewState {
    pub database: Database,
    pub data_dir: PathBuf,
    pub file_access_config: Arc<FileAccessConfig>,
    pub git_review: Arc<GitReviewService>,
    pub jobs: Arc<JobRuntime>,
    thread_deleter: ChatThreadDeleter,
    chat_models: DesktopChatModels,
}

impl GitReviewState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            database: container.database().clone(),
            data_dir: container.core.data_dir().to_path_buf(),
            file_access_config: container.file_access_config(),
            git_review: Arc::clone(container.git_review()),
            jobs: Arc::clone(container.jobs()),
            thread_deleter: container.thread_deleter(),
            chat_models: container.chat_models(),
        }
    }

    pub fn review_threads(&self) -> &dyn crate::features::git_review::service::ReviewThreads {
        &self.thread_deleter
    }

    pub async fn is_known_explorer_folder(&self, canonical_root: &str) -> Result<bool> {
        crate::features::explorer::folders::is_known(&self.database, canonical_root).await
    }

    pub async fn chat_llm_for(
        &self,
        conversation_id: &str,
        requirements: ModelRequirements,
    ) -> Result<PinnedModel> {
        use crate::features::conversation::chat::ports::ChatModels;
        self.chat_models
            .chat_llm_for(conversation_id, None, requirements)
            .await
    }
}

/// Narrow state for the `hub` plugin and in-app host lifecycle commands.
#[derive(Clone)]
pub struct HubState {
    pub database: Database,
    pub data_dir: PathBuf,
    pub jobs: Arc<JobRuntime>,
    pub background: Arc<BackgroundTasks>,
    vector_search: Arc<dyn DenyFilteredVectorSearch>,
    embedder: Arc<dyn EmbeddingPort>,
    hybrid_factory: Arc<dyn HybridSearchFactory>,
    content_storage: Arc<dyn NamedBlobAdoption>,
    file_access: Arc<dyn AllowedPathPolicy>,
    reindex_runner: Arc<dyn ReindexRunner>,
    saved_memory: SavedMemoryIndexer,
}

impl HubState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            database: container.database().clone(),
            data_dir: container.core.data_dir().to_path_buf(),
            jobs: Arc::clone(container.jobs()),
            background: Arc::clone(container.core.background()),
            vector_search: container.hub_vector_search(),
            embedder: container.hub_embedder(),
            hybrid_factory: container.search.hybrid_search_factory(),
            content_storage: Arc::clone(container.indexing.named_blob_adoption()),
            file_access: container.hub_path_policy(),
            reindex_runner: container.hub_reindex_runner(),
            saved_memory: container.saved_memory_indexer(),
        }
    }

    pub fn reindex_runner(&self) -> Arc<dyn ReindexRunner> {
        Arc::clone(&self.reindex_runner)
    }

    pub fn mount_hub(&self, config: HubConfig) -> HubHandle {
        let deps = HubMountDeps {
            database: self.database.clone(),
            data_dir: self.data_dir.clone(),
            vector_search: Arc::clone(&self.vector_search),
            embedder: Arc::clone(&self.embedder),
            hybrid_factory: Arc::clone(&self.hybrid_factory),
            content_storage: Arc::clone(&self.content_storage),
            file_access: Arc::clone(&self.file_access),
            reindex_runner: Arc::clone(&self.reindex_runner),
            background: Arc::clone(&self.background),
        };
        sourcework_hub_server::mount::mount_hub(deps, config)
    }

    pub async fn index_saved_memory(&self, item_id: &str) {
        self.saved_memory.index_saved_memory(item_id).await;
    }
}

/// Narrow state for indexing IPC commands (`interfaces/commands/indexing.rs`
/// and `features/indexing/commands.rs`).
#[derive(Clone)]
pub struct IndexingCommandState {
    pub document_repository: Arc<dyn DocumentRepository>,
    pub document_scope: Arc<dyn DocumentScopePort>,
    pub file_access_config: Arc<FileAccessConfig>,
    pub active_embedding: ActiveEmbedding,
    pub get_settings_use_case: Arc<GetSettingsUseCase>,
    pub settings_repository: Arc<dyn SettingsRepositoryPort>,
    pub hub_spoke_trigger: Arc<dyn HubSpokeTriggerPort>,
    pub index_file_use_case: Arc<IndexFileUseCase>,
    pub index_directory_use_case: Arc<IndexDirectoryUseCase>,
    pub reindex_document_use_case: Arc<ReindexDocumentUseCase>,
    pub delete_document_use_case: Arc<DeleteDocumentUseCase>,
    pub rename_document_use_case: Arc<RenameDocumentUseCase>,
    pub index_runs: Arc<IndexRuns>,
    pub indexing_state: Arc<IndexingState>,
}

impl IndexingCommandState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            document_repository: container.document_repository(),
            document_scope: container.document_scope(),
            file_access_config: container.file_access_config(),
            active_embedding: container.active_embedding(),
            get_settings_use_case: container.get_settings_use_case(),
            settings_repository: Arc::clone(container.settings_repository()),
            hub_spoke_trigger: container.hub_spoke_trigger(),
            index_file_use_case: container.index_file_use_case(),
            index_directory_use_case: container.index_directory_use_case(),
            reindex_document_use_case: container.reindex_document_use_case(),
            delete_document_use_case: container.delete_document_use_case(),
            rename_document_use_case: container.rename_document_use_case(),
            index_runs: Arc::clone(container.indexing.index_runs()),
            indexing_state: Arc::clone(container.indexing.indexing_state()),
        }
    }

    pub async fn get_or_load_embedding(&self) -> Result<Arc<dyn EmbeddingPort>> {
        self.active_embedding.get_or_load().await
    }
}

/// Narrow state for the `memory` plugin and commands.
#[derive(Clone)]
pub struct MemoryState {
    pub database: Database,
    pub hub_spoke_trigger: Arc<dyn HubSpokeTriggerPort>,
    saved_memory: SavedMemoryIndexer,
}

impl MemoryState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            database: container.database().clone(),
            hub_spoke_trigger: container.hub_spoke_trigger(),
            saved_memory: container.saved_memory_indexer(),
        }
    }

    pub async fn index_saved_memory(&self, item_id: &str) {
        self.saved_memory.index_saved_memory(item_id).await;
    }
}

/// Narrow state for the `search` plugin and commands.
#[derive(Clone)]
pub struct SearchState {
    pub database: Database,
    pub chunk_repository: Arc<dyn ChunkRepositoryPort>,
    pub document_metadata_mutator: Arc<dyn DocumentMetadataMutationPort>,
    pub download_manager: Arc<dyn DownloadManager>,
    pub active_embedding: ActiveEmbedding,
    pub hybrid_search_use_case: Arc<HybridSearchUseCase>,
    pub semantic_search_use_case: Arc<SemanticSearchUseCase>,
    pub search_service: Arc<dyn SearchServiceTrait>,
    pub search_enrichment_service: Arc<dyn SearchEnrichmentServiceTrait>,
    pub tag_service: Arc<dyn TagServiceTrait>,
    pub metrics: Arc<Metrics>,
    pub models_path: PathBuf,
    pub query_cache: Arc<QueryCache>,
    pub reranker: Arc<LlamaReranker>,
    pub runtime_index: Arc<RuntimeVectorIndex>,
    pub security_context: Arc<SecurityContext>,
}

impl SearchState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            database: container.database().clone(),
            chunk_repository: container.chunk_repository(),
            document_metadata_mutator: container.document_metadata_mutator(),
            download_manager: Arc::clone(container.ai.download_manager()),
            active_embedding: container.active_embedding(),
            hybrid_search_use_case: container.hybrid_search_use_case(),
            semantic_search_use_case: container.semantic_search_use_case(),
            search_service: container.search_service(),
            search_enrichment_service: container.search_enrichment_service(),
            tag_service: Arc::clone(container.library.tag_service()),
            metrics: container.metrics(),
            models_path: container.models_path(),
            query_cache: Arc::clone(container.query_cache()),
            reranker: container.reranker(),
            runtime_index: container.search.runtime_index(),
            security_context: Arc::clone(container.security_context()),
        }
    }

    pub fn embedding_identity(&self) -> Option<String> {
        self.runtime_index.identity()
    }

    pub async fn get_or_load_embedding(&self) -> Result<Arc<dyn EmbeddingPort>> {
        self.active_embedding.get_or_load().await
    }
}

/// Narrow state for the `web` plugin and commands.
#[derive(Clone)]
pub struct WebState {
    pub database: Database,
    pub background: Arc<BackgroundTasks>,
    pub article_extractor_service: Arc<dyn ArticleExtractorServiceTrait>,
    pub chat_images_service: Arc<ChatImageService>,
    pub conversation_service: Arc<dyn ConversationServiceTrait>,
    pub document_scope: Arc<dyn DocumentScopePort>,
    pub active_embedding: ActiveEmbedding,
    pub get_url_preview_use_case: Arc<GetUrlPreviewUseCase>,
    pub hub_spoke_trigger: Arc<dyn HubSpokeTriggerPort>,
    pub ingest_web_url_use_case: Arc<IngestWebUrlUseCase>,
    pub jobs: Arc<JobRuntime>,
    pub metrics: Arc<Metrics>,
    pub web_archive: Arc<dyn WebArchiveServiceTrait>,
    pub web_page_snapshots: Arc<WebPageSnapshotService>,
    pub web_service: Arc<WebService>,
    pub settings_repository: Arc<dyn SettingsRepositoryPort>,
    pub credentials: Arc<dyn CredentialsPort>,
}

impl WebState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            database: container.database().clone(),
            background: Arc::clone(container.core.background()),
            article_extractor_service: container.article_extractor_service(),
            chat_images_service: container.chat_images_service(),
            conversation_service: container.conversation_service(),
            document_scope: container.document_scope(),
            active_embedding: container.active_embedding(),
            get_url_preview_use_case: container.get_url_preview_use_case(),
            hub_spoke_trigger: container.hub_spoke_trigger(),
            ingest_web_url_use_case: container.ingest_web_url_use_case(),
            jobs: Arc::clone(container.jobs()),
            metrics: container.metrics(),
            web_archive: container.web_archive(),
            web_page_snapshots: container.web_page_snapshots(),
            web_service: container.web_service(),
            settings_repository: Arc::clone(container.settings_repository()),
            credentials: container.credentials(),
        }
    }

    pub async fn get_or_load_embedding(&self) -> Result<Arc<dyn EmbeddingPort>> {
        self.active_embedding.get_or_load().await
    }

    pub fn load_source_finders_at_launch(&self, runtime: &tokio::runtime::Handle) {
        crate::features::web::sources::load_at_launch(
            Arc::clone(&self.web_service),
            Arc::clone(&self.settings_repository),
            Arc::clone(&self.credentials),
            &self.background,
            runtime,
        );
    }
}

/// Narrow state for `interfaces/commands/cloud_models.rs`.
#[derive(Clone)]
pub struct CloudModelsState {
    pub credentials: Arc<dyn CredentialsPort>,
    pub get_settings_use_case: Arc<GetSettingsUseCase>,
}

impl CloudModelsState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            credentials: container.credentials(),
            get_settings_use_case: container.get_settings_use_case(),
        }
    }
}

/// Narrow state for `interfaces/commands/document_list.rs`.
#[derive(Clone)]
pub struct DocumentListState {
    pub database: Database,
    pub document_repository: Arc<dyn DocumentRepository>,
    pub web_archive: Arc<dyn WebArchiveServiceTrait>,
}

impl DocumentListState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            database: container.database().clone(),
            document_repository: container.document_repository(),
            web_archive: container.web_archive(),
        }
    }
}

/// Narrow state for `interfaces/commands/model_setup.rs`.
#[derive(Clone)]
pub struct ModelSetupState {
    pub database: Database,
    pub credentials: Arc<dyn CredentialsPort>,
    pub downloaded_models: Arc<dyn DownloadedModelRepository>,
    pub download_model_use_case: Arc<DownloadModelUseCase>,
    pub get_settings_use_case: Arc<GetSettingsUseCase>,
    pub machine_profile_probe: Arc<dyn MachineProfileProbe>,
    pub models_path: PathBuf,
}

impl ModelSetupState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            database: container.database().clone(),
            credentials: container.credentials(),
            downloaded_models: container.downloaded_models(),
            download_model_use_case: container.download_model_use_case(),
            get_settings_use_case: container.get_settings_use_case(),
            machine_profile_probe: container.machine_profile_probe(),
            models_path: container.models_path(),
        }
    }
}

/// Narrow state for `interfaces/commands/tutor_chat.rs`.
#[derive(Clone)]
pub struct TutorChatState {
    pub database: Database,
    pub security_context: Arc<SecurityContext>,
}

impl TutorChatState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            database: container.database().clone(),
            security_context: Arc::clone(container.security_context()),
        }
    }
}
