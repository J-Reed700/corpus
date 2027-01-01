//! Narrow per-feature Tauri `State` structs for leaf, utility, and system
//! domains. Each struct holds ONLY the concrete/port handles that feature's
//! commands actually use — never the monolithic [`Container`].

use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::features::backup::archive::service::ArchiveService;
use crate::features::backup::use_cases::{
    CreateBackupUseCase, RestoreBackupUseCase, StartAutoBackupUseCase, StartupAutoBackupUseCase,
    StopAutoBackupUseCase,
};
use crate::features::corpus::service::CompositeCorpusService;
use crate::features::credentials::use_cases::SetApiKeyUseCase;
use crate::features::embedding::runtime::ActiveEmbedding;
use crate::features::extraction::use_cases::{
    ExtractAndResolveLinksUseCase, ExtractDocumentTitleUseCase, ParseWikilinksUseCase,
    ResolveWikilinkUseCase,
};
use crate::features::file::use_cases::{
    GetFileMetadataUseCase, GetFilePathByIdUseCase, ListCitingConversationsUseCase,
    OpenFileByIdUseCase, OpenFileUseCase, ReadFileBytesUseCase, ReadFileContentUseCase,
    ShowInFolderUseCase,
};
use crate::features::function_calling::{FunctionExecutorTrait, FunctionRegistryTrait};
use crate::features::health::use_cases::HealthCheckUseCase;
use crate::features::indexing::engine::IndexingState;
use crate::features::indexing::use_cases::IndexFileUseCase;
use crate::features::initialization::use_cases::InitializeDatabaseUseCase;
use crate::features::llm::di::{ModelRequest, RoleModels};
use crate::features::llm::instances::{LlmInstances, LoadedInstance};
use crate::features::llm::use_cases::{
    CheckModelDownloadedUseCase, GetAvailableModelsUseCase, GetModelPathUseCase,
    GetSystemCapabilitiesUseCase, ListDownloadedModelsUseCase,
};
use crate::features::mentions::use_cases::{
    CreateMentionUseCase, DeleteMentionUseCase, ExtractMentionsUseCase, GetBacklinksUseCase,
    GetMentionsByTypeUseCase, GetMentionsForDocumentUseCase, SearchMentionsUseCase,
};
use crate::features::metrics::use_cases::GetMetricsUseCase;
use crate::features::search::query_cache::QueryCache;
use crate::features::search::use_cases::HybridSearchUseCase;
use crate::features::settings::use_cases::{
    ExportSettingsUseCase, GetSettingsUseCase, ImportSettingsUseCase, ResetSettingsUseCase,
    UpdateSettingsUseCase, ValidateSettingsUseCase,
};
use crate::features::speech::engine::KokoroSpeech;
use crate::features::stats::use_cases::{GetCorpusShapeUseCase, GetSystemStatsUseCase};
use crate::features::tags::use_cases::{
    ApplyTagsUseCase, AutoTagAllDocumentsUseCase, CreateTagUseCase, DeleteTagUseCase,
    GenerateTagsUseCase, GetTagsUseCase, RemoveTagFromDocumentUseCase, SearchByTagUseCase,
    UpdateTagUseCase,
};
use crate::features::updates::use_cases::{CheckForUpdatesUseCase, GetCurrentVersionUseCase};
use crate::features::vault::events::VaultConflictDto;
use crate::features::vault::watcher::{RescanLock, RescanSummary, WriteSuppressionRegistry};
use crate::features::vault::writeback::VaultWriterHandle;
use crate::features::web::use_cases::IngestWebUrlUseCase;
use crate::features::web::WebArchiveServiceTrait;
use crate::infrastructure::passage_index::EmbedTurns;
use crate::infrastructure::security::{FileAccessConfig, SecurityContext};
use crate::interfaces::di::Container;
use sourcework_core::application::ports::download_manager::DownloadManager;
use sourcework_core::application::ports::file_library::FileLibraryPort;
use sourcework_core::application::ports::llm_port::{InvalidationCause, PinnedModel};
use sourcework_core::application::ports::{
    ActivitySource, BackupPort, ChunkRepositoryPort, CredentialsPort, DocumentRepository,
    EmbeddingPort, FavoritesRepositoryPort, HubSpokeTriggerPort, LLMPort,
    RecentDocumentsRepositoryPort, SettingsRepositoryPort, SettingsSideEffectsPort,
    TranscriptionPort,
};
use sourcework_core::domain::repositories::DownloadedModelRepository;
use sourcework_core::shared::error::{AppError, Result};
use sourcework_core::shared::runtime::background::BackgroundTasks;
use sourcework_runtime::edits::ContentEdits;
use sourcework_runtime::jobs::JobRuntime;
use sourcework_runtime::persistence::Database;

/// Narrow state for the `activity` plugin.
#[derive(Clone)]
pub struct ActivityState {
    sources: Vec<Arc<dyn ActivitySource>>,
    changes: Vec<watch::Receiver<u64>>,
    background: Arc<BackgroundTasks>,
    index_turns: Option<Arc<EmbedTurns>>,
}

impl ActivityState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            sources: container.activity_sources(),
            changes: container.activity_changes(),
            background: Arc::clone(container.core.background()),
            index_turns: container.index_turns().cloned(),
        }
    }

    pub fn sources(&self) -> &[Arc<dyn ActivitySource>] {
        &self.sources
    }

    pub fn changes(&self) -> Vec<watch::Receiver<u64>> {
        self.changes.clone()
    }

    pub fn background(&self) -> &Arc<BackgroundTasks> {
        &self.background
    }

    pub fn index_turns(&self) -> Option<&Arc<EmbedTurns>> {
        self.index_turns.as_ref()
    }
}

/// Narrow state for the `backup` plugin and commands.
#[derive(Clone)]
pub struct BackupState {
    pub database: Database,
    pub data_dir: PathBuf,
    pub backups_path: PathBuf,
    pub exports_path: PathBuf,
    pub backup_port: Arc<dyn BackupPort>,
    pub create_backup_use_case: Arc<CreateBackupUseCase>,
    pub restore_backup_use_case: Arc<RestoreBackupUseCase>,
    pub start_auto_backup_use_case: Arc<StartAutoBackupUseCase>,
    pub stop_auto_backup_use_case: Arc<StopAutoBackupUseCase>,
    pub startup_auto_backup_use_case: Arc<StartupAutoBackupUseCase>,
    pub archive_service: Arc<ArchiveService>,
}

impl BackupState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            database: container.database().clone(),
            data_dir: container.core.data_dir().to_path_buf(),
            backups_path: container.backups_path(),
            exports_path: container.exports_path(),
            backup_port: Arc::clone(container.system.backup_port()),
            create_backup_use_case: Arc::clone(container.system.create_backup_use_case()),
            restore_backup_use_case: Arc::clone(container.system.restore_backup_use_case()),
            start_auto_backup_use_case: Arc::clone(container.system.start_auto_backup_use_case()),
            stop_auto_backup_use_case: Arc::clone(container.system.stop_auto_backup_use_case()),
            startup_auto_backup_use_case: Arc::clone(
                container.system.startup_auto_backup_use_case(),
            ),
            archive_service: Arc::clone(container.system.archive_service()),
        }
    }
}

/// Narrow state for the `batch` plugin.
#[derive(Clone)]
pub struct BatchState {
    pub database: Database,
    pub data_dir: PathBuf,
    pub file_access_config: Arc<FileAccessConfig>,
    pub settings_repo: Arc<dyn SettingsRepositoryPort>,
    pub hub_spoke_trigger: Arc<dyn HubSpokeTriggerPort>,
    pub jobs: Arc<JobRuntime>,
    pub active_embedding: ActiveEmbedding,
    pub index_file_use_case: Arc<IndexFileUseCase>,
    pub ingest_web_url_use_case: Arc<IngestWebUrlUseCase>,
}

impl BatchState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            database: container.database().clone(),
            data_dir: container.core.data_dir().to_path_buf(),
            file_access_config: container.file_access_config(),
            settings_repo: Arc::clone(container.settings_repository()),
            hub_spoke_trigger: container.hub_spoke_trigger(),
            jobs: Arc::clone(container.jobs()),
            active_embedding: container.active_embedding(),
            index_file_use_case: Arc::clone(container.indexing.index_file_use_case()),
            ingest_web_url_use_case: Arc::clone(container.indexing.ingest_web_url_use_case()),
        }
    }

    pub async fn get_or_load_embedding(&self) -> Result<Arc<dyn EmbeddingPort>> {
        self.active_embedding.get_or_load().await
    }
}

/// Narrow state for the `cache` plugin.
#[derive(Clone)]
pub struct CacheState {
    pub query_cache: Arc<QueryCache>,
}

impl CacheState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            query_cache: Arc::clone(container.query_cache()),
        }
    }
}

/// Releases the active compare run slot when the run finishes or is dropped.
pub struct CompareRunGuard {
    run_id: String,
    active_run: Arc<parking_lot::Mutex<Option<(String, CancellationToken)>>>,
}

impl Drop for CompareRunGuard {
    fn drop(&mut self) {
        let mut slot = self.active_run.lock();
        if slot.as_ref().is_some_and(|(id, _)| *id == self.run_id) {
            *slot = None;
        }
    }
}

/// Narrow state for the `compare` plugin.
#[derive(Clone)]
pub struct CompareState {
    pub document_repository: Arc<dyn DocumentRepository>,
    pub hybrid_search_use_case: Arc<HybridSearchUseCase>,
    pub chunk_repository: Arc<dyn ChunkRepositoryPort>,
    role_models: RoleModels,
    active_run: Arc<parking_lot::Mutex<Option<(String, CancellationToken)>>>,
}

impl CompareState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            document_repository: container.document_repository(),
            hybrid_search_use_case: container.hybrid_search_use_case(),
            chunk_repository: container.chunk_repository(),
            role_models: container.role_models(),
            active_run: Arc::new(parking_lot::Mutex::new(None)),
        }
    }

    pub async fn default_chat_llm(&self) -> Result<Arc<dyn LLMPort>> {
        Ok(self
            .role_models
            .llm_for(&ModelRequest::default_chat())
            .await?
            .llm)
    }

    /// Starts the compare run the page named `run_id`, cancelling any previous
    /// in-flight run.
    pub fn begin_run(&self, run_id: String) -> (CancellationToken, CompareRunGuard) {
        let token = CancellationToken::new();
        let previous = self
            .active_run
            .lock()
            .replace((run_id.clone(), token.clone()));
        if let Some((_, old_token)) = previous {
            old_token.cancel();
        }
        (
            token,
            CompareRunGuard {
                run_id,
                active_run: Arc::clone(&self.active_run),
            },
        )
    }

    /// Cancels the compare run named `run_id`. False when it is no longer the
    /// one running: a late cancel never stops the run that replaced it.
    pub fn cancel_run(&self, run_id: &str) -> bool {
        let slot = self.active_run.lock();
        match slot.as_ref().filter(|(active, _)| active == run_id) {
            Some((_, token)) => {
                token.cancel();
                true
            }
            None => false,
        }
    }
}

/// Narrow state for the `corpus` plugin.
#[derive(Clone)]
pub struct CorpusState {
    pub corpus: Arc<CompositeCorpusService>,
}

impl CorpusState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            corpus: Arc::clone(container.corpus()),
        }
    }
}

/// Narrow state for the `download` plugin's model-cancellation command.
#[derive(Clone)]
pub struct DownloadPluginState {
    pub download_manager: Arc<dyn DownloadManager>,
    pub downloaded_models: Arc<dyn DownloadedModelRepository>,
}

impl DownloadPluginState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            download_manager: Arc::clone(container.ai.download_manager()),
            downloaded_models: container.downloaded_models(),
        }
    }
}

/// Narrow state for the `edits` plugin.
#[derive(Clone)]
pub struct EditsState {
    pub content_edits: Arc<ContentEdits>,
}

impl EditsState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            content_edits: Arc::clone(container.content_edits()),
        }
    }
}

/// Narrow state for the `extraction` plugin and commands.
#[derive(Clone)]
pub struct ExtractionState {
    pub parse_wikilinks_use_case: Arc<ParseWikilinksUseCase>,
    pub extract_document_title_use_case: Arc<ExtractDocumentTitleUseCase>,
    pub resolve_wikilink_use_case: Arc<ResolveWikilinkUseCase>,
    pub extract_and_resolve_links_use_case: Arc<ExtractAndResolveLinksUseCase>,
}

impl ExtractionState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            parse_wikilinks_use_case: container.parse_wikilinks_use_case(),
            extract_document_title_use_case: container.extract_document_title_use_case(),
            resolve_wikilink_use_case: container.resolve_wikilink_use_case(),
            extract_and_resolve_links_use_case: container.extract_and_resolve_links_use_case(),
        }
    }
}

/// Narrow state for the `favorites` plugin and commands.
#[derive(Clone)]
pub struct FavoritesState {
    pub favorites_repository: Arc<dyn FavoritesRepositoryPort>,
}

impl FavoritesState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            favorites_repository: container.favorites_repository(),
        }
    }
}

/// Narrow state for the `file` plugin and custom-collection commands.
#[derive(Clone)]
pub struct FileState {
    pub database: Database,
    pub background: Arc<BackgroundTasks>,
    pub indexing_state: Arc<IndexingState>,
    pub file_library: Arc<dyn FileLibraryPort>,
    pub get_corpus_shape_use_case: Arc<GetCorpusShapeUseCase>,
    pub get_file_metadata_use_case: Arc<GetFileMetadataUseCase>,
    pub get_file_path_by_id_use_case: Arc<GetFilePathByIdUseCase>,
    pub list_citing_conversations_use_case: Arc<ListCitingConversationsUseCase>,
    pub open_file_use_case: Arc<OpenFileUseCase>,
    pub open_file_by_id_use_case: Arc<OpenFileByIdUseCase>,
    pub read_file_bytes_use_case: Arc<ReadFileBytesUseCase>,
    pub read_file_content_use_case: Arc<ReadFileContentUseCase>,
    pub recent_documents_repository: Arc<dyn RecentDocumentsRepositoryPort>,
    pub show_in_folder_use_case: Arc<ShowInFolderUseCase>,
    pub web_archive: Arc<dyn WebArchiveServiceTrait>,
}

impl FileState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            database: container.database().clone(),
            background: Arc::clone(container.core.background()),
            indexing_state: Arc::clone(container.indexing.indexing_state()),
            file_library: container.file_library(),
            get_corpus_shape_use_case: container.get_corpus_shape_use_case(),
            get_file_metadata_use_case: container.get_file_metadata_use_case(),
            get_file_path_by_id_use_case: container.get_file_path_by_id_use_case(),
            list_citing_conversations_use_case: container.list_citing_conversations_use_case(),
            open_file_use_case: container.open_file_use_case(),
            open_file_by_id_use_case: container.open_file_by_id_use_case(),
            read_file_bytes_use_case: container.read_file_bytes_use_case(),
            read_file_content_use_case: container.read_file_content_use_case(),
            recent_documents_repository: container.recent_documents_repository(),
            show_in_folder_use_case: container.show_in_folder_use_case(),
            web_archive: container.web_archive(),
        }
    }
}

/// Narrow state for the `function_calling` plugin and commands.
#[derive(Clone)]
pub struct FunctionCallingState {
    pub function_registry: Arc<dyn FunctionRegistryTrait>,
    pub function_executor: Arc<dyn FunctionExecutorTrait>,
    pub security_context: Arc<SecurityContext>,
}

impl FunctionCallingState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            function_registry: Arc::clone(container.function_registry()),
            function_executor: Arc::clone(container.function_executor()),
            security_context: Arc::clone(container.security_context()),
        }
    }
}

/// Narrow state for the `health` plugin and commands.
#[derive(Clone)]
pub struct HealthState {
    pub health_check_use_case: Arc<HealthCheckUseCase>,
    pub get_system_stats_use_case: Arc<GetSystemStatsUseCase>,
    pub initialize_database_use_case: Arc<InitializeDatabaseUseCase>,
    llm_instances: Arc<LlmInstances>,
}

impl HealthState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            health_check_use_case: container.health_check_use_case(),
            get_system_stats_use_case: container.get_system_stats_use_case(),
            initialize_database_use_case: container.initialize_database_use_case(),
            llm_instances: Arc::clone(&container.engines().llm_instances),
        }
    }

    pub fn loaded_models(&self) -> Vec<LoadedInstance> {
        self.llm_instances.snapshot()
    }
}

/// Narrow state for the `huggingface` plugin.
#[derive(Clone)]
pub struct HuggingFaceState {
    pub credentials: Arc<dyn CredentialsPort>,
}

impl HuggingFaceState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            credentials: container.credentials(),
        }
    }
}

/// Narrow state for the `jobs` plugin.
#[derive(Clone)]
pub struct JobsState {
    pub jobs: Arc<JobRuntime>,
}

impl JobsState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            jobs: Arc::clone(container.jobs()),
        }
    }
}

/// Narrow state for the `llm` commands.
#[derive(Clone)]
pub struct LlmState {
    pub check_model_downloaded_use_case: Arc<CheckModelDownloadedUseCase>,
    pub get_available_models_use_case: Arc<GetAvailableModelsUseCase>,
    pub get_model_path_use_case: Arc<GetModelPathUseCase>,
    pub get_system_capabilities_use_case: Arc<GetSystemCapabilitiesUseCase>,
    pub list_models_use_case: Arc<ListDownloadedModelsUseCase>,
}

impl LlmState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            check_model_downloaded_use_case: container.check_model_downloaded_use_case(),
            get_available_models_use_case: container.get_available_models_use_case(),
            get_model_path_use_case: container.get_model_path_use_case(),
            get_system_capabilities_use_case: container.get_system_capabilities_use_case(),
            list_models_use_case: container.list_models_use_case(),
        }
    }
}

/// Narrow state for the `mentions` plugin and commands.
#[derive(Clone)]
pub struct MentionsState {
    pub create_mention_use_case: Arc<CreateMentionUseCase>,
    pub delete_mention_use_case: Arc<DeleteMentionUseCase>,
    pub extract_mentions_use_case: Arc<ExtractMentionsUseCase>,
    pub get_backlinks_use_case: Arc<GetBacklinksUseCase>,
    pub get_mentions_by_type_use_case: Arc<GetMentionsByTypeUseCase>,
    pub get_mentions_for_document_use_case: Arc<GetMentionsForDocumentUseCase>,
    pub search_mentions_use_case: Arc<SearchMentionsUseCase>,
}

impl MentionsState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            create_mention_use_case: container.create_mention_use_case(),
            delete_mention_use_case: container.delete_mention_use_case(),
            extract_mentions_use_case: container.extract_mentions_use_case(),
            get_backlinks_use_case: container.get_backlinks_use_case(),
            get_mentions_by_type_use_case: container.get_mentions_by_type_use_case(),
            get_mentions_for_document_use_case: container.get_mentions_for_document_use_case(),
            search_mentions_use_case: container.search_mentions_use_case(),
        }
    }
}

/// Narrow state for the `metrics` commands.
#[derive(Clone)]
pub struct MetricsState {
    pub get_metrics_use_case: Arc<GetMetricsUseCase>,
}

impl MetricsState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            get_metrics_use_case: container.get_metrics_use_case(),
        }
    }
}

/// Narrow state for the `qa` plugin and commands.
#[derive(Clone)]
pub struct QaState {
    role_models: RoleModels,
}

impl QaState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            role_models: container.role_models(),
        }
    }

    pub async fn pinned_default_chat_llm(&self) -> Result<PinnedModel> {
        self.role_models
            .llm_for(&ModelRequest::default_chat())
            .await
    }
}

/// Narrow state for the `recent` commands.
#[derive(Clone)]
pub struct RecentState {
    pub recent_documents_repository: Arc<dyn RecentDocumentsRepositoryPort>,
}

impl RecentState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            recent_documents_repository: container.recent_documents_repository(),
        }
    }
}

/// Narrow state for the `references` plugin and commands.
#[derive(Clone)]
pub struct ReferencesState {
    pub database: Database,
}

impl ReferencesState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            database: container.database().clone(),
        }
    }
}

/// Narrow state for the `settings` plugin.
#[derive(Clone)]
pub struct SettingsState {
    pub credentials: Arc<dyn CredentialsPort>,
    pub settings_repository: Arc<dyn SettingsRepositoryPort>,
    pub get_settings_use_case: Arc<GetSettingsUseCase>,
    pub export_settings_use_case: Arc<ExportSettingsUseCase>,
    pub validate_settings_use_case: Arc<ValidateSettingsUseCase>,
    pub set_api_key_use_case: Arc<SetApiKeyUseCase>,
    settings_side_effects: Arc<dyn SettingsSideEffectsPort>,
    data_dir: PathBuf,
    llm_instances: Arc<LlmInstances>,
}

impl SettingsState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            credentials: container.credentials(),
            settings_repository: Arc::clone(container.settings_repository()),
            get_settings_use_case: container.get_settings_use_case(),
            export_settings_use_case: container.export_settings_use_case(),
            validate_settings_use_case: container.validate_settings_use_case(),
            set_api_key_use_case: container.set_api_key_use_case(),
            settings_side_effects: Arc::clone(&container.services().settings_side_effects),
            data_dir: container.core.data_dir().to_path_buf(),
            llm_instances: Arc::clone(&container.engines().llm_instances),
        }
    }

    pub fn update_settings_use_case(&self) -> Arc<UpdateSettingsUseCase> {
        Arc::new(
            UpdateSettingsUseCase::with_side_effects(
                Arc::clone(&self.settings_repository),
                Arc::clone(&self.settings_side_effects),
            )
            .with_app_data_dir(self.data_dir.clone()),
        )
    }

    pub fn reset_settings_use_case(&self) -> Arc<ResetSettingsUseCase> {
        Arc::new(ResetSettingsUseCase::with_side_effects(
            Arc::clone(&self.settings_repository),
            Arc::clone(&self.settings_side_effects),
        ))
    }

    pub fn import_settings_use_case(&self) -> Arc<ImportSettingsUseCase> {
        Arc::new(ImportSettingsUseCase::with_side_effects(
            Arc::clone(&self.settings_repository),
            Arc::clone(&self.settings_side_effects),
        ))
    }

    pub fn invalidate_llm_instances(&self, cause: InvalidationCause) {
        self.llm_instances.invalidate(&cause);
    }
}

/// Narrow state for the `speech` plugin and commands.
#[derive(Clone)]
pub struct SpeechState {
    pub speech: Arc<KokoroSpeech>,
}

impl SpeechState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            speech: container.speech(),
        }
    }
}

/// Narrow state for the `tags` plugin and commands.
#[derive(Clone)]
pub struct TagsState {
    pub apply_tags_use_case: Arc<ApplyTagsUseCase>,
    pub auto_tag_all_documents_use_case: Arc<AutoTagAllDocumentsUseCase>,
    pub create_tag_use_case: Arc<CreateTagUseCase>,
    pub delete_tag_use_case: Arc<DeleteTagUseCase>,
    pub generate_tags_use_case: Arc<GenerateTagsUseCase>,
    pub get_tags_use_case: Arc<GetTagsUseCase>,
    pub remove_tag_from_document_use_case: Arc<RemoveTagFromDocumentUseCase>,
    pub search_by_tag_use_case: Arc<SearchByTagUseCase>,
    pub update_tag_use_case: Arc<UpdateTagUseCase>,
    role_models: RoleModels,
}

impl TagsState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            apply_tags_use_case: container.apply_tags_use_case(),
            auto_tag_all_documents_use_case: container.auto_tag_all_documents_use_case(),
            create_tag_use_case: container.create_tag_use_case(),
            delete_tag_use_case: container.delete_tag_use_case(),
            generate_tags_use_case: container.generate_tags_use_case(),
            get_tags_use_case: container.get_tags_use_case(),
            remove_tag_from_document_use_case: container.remove_tag_from_document_use_case(),
            search_by_tag_use_case: container.search_by_tag_use_case(),
            update_tag_use_case: container.update_tag_use_case(),
            role_models: container.role_models(),
        }
    }

    pub async fn default_chat_llm(&self) -> Result<Arc<dyn LLMPort>> {
        Ok(self
            .role_models
            .llm_for(&ModelRequest::default_chat())
            .await?
            .llm)
    }
}

/// Narrow state for the `transcription` plugin and commands.
#[derive(Clone)]
pub struct TranscriptionState {
    pub file_access_config: Arc<FileAccessConfig>,
    pub transcription_port: Arc<dyn TranscriptionPort>,
}

impl TranscriptionState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            file_access_config: container.file_access_config(),
            transcription_port: container.transcription_port(),
        }
    }
}

/// Narrow state for the `updates` plugin and commands.
#[derive(Clone)]
pub struct UpdatesState {
    pub check_for_updates_use_case: Arc<CheckForUpdatesUseCase>,
    pub get_version_info_use_case: Arc<GetCurrentVersionUseCase>,
}

impl UpdatesState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            check_for_updates_use_case: container.check_for_updates_use_case(),
            get_version_info_use_case: container.get_version_info_use_case(),
        }
    }
}

/// Narrow state for the `vault` plugin.
#[derive(Clone)]
pub struct VaultState {
    database: Database,
    get_settings: Arc<GetSettingsUseCase>,
    app_handle: Option<tauri::AppHandle>,
    vault_write_suppression: WriteSuppressionRegistry,
    vault_rescan_lock: RescanLock,
    background: Arc<BackgroundTasks>,
    vault_writer: VaultWriterHandle,
}

impl VaultState {
    pub fn from_container(container: &Container) -> Self {
        let services = container.services();
        Self {
            database: container.database().clone(),
            get_settings: container.get_settings_use_case(),
            app_handle: container.runtime().app_handle.clone(),
            vault_write_suppression: services.vault_write_suppression.clone(),
            vault_rescan_lock: services.vault_rescan_lock.clone(),
            background: Arc::clone(container.core.background()),
            vault_writer: services.vault_writer.clone(),
        }
    }

    pub async fn rescan_vault(&self) -> Result<RescanSummary> {
        let settings = self
            .get_settings
            .execute()
            .await
            .map_err(|e| AppError::InvalidConfig(format!("Failed to load settings: {}", e)))?;
        if !settings.vault.enabled || !settings.vault.watch_external_changes {
            return Ok(RescanSummary::default());
        }
        let vault_root =
            sourcework_core::shared::fs::roots::resolve_vault_root(&settings.vault.vault_path)
                .ok_or_else(|| {
                    AppError::InvalidConfig(
                        "Vault root could not be resolved (no home directory)".to_string(),
                    )
                })?;
        let app_handle = self.app_handle.clone().ok_or_else(|| {
            AppError::InvalidConfig(
                "AppHandle not installed — Container constructed without with_app_handle"
                    .to_string(),
            )
        })?;
        let app_handle_cell = Arc::new(std::sync::RwLock::new(Some(app_handle)));
        crate::features::vault::watcher::rescan_vault(
            self.database.clone(),
            vault_root,
            self.vault_write_suppression.clone(),
            &self.vault_rescan_lock,
            app_handle_cell,
            Arc::clone(&self.background),
            Some(&self.vault_writer),
        )
        .await
    }

    pub async fn list_vault_conflicts(&self) -> Result<Vec<VaultConflictDto>> {
        crate::features::vault::repository::list_vault_conflicts(&self.database).await
    }

    pub async fn dismiss_vault_conflicts(&self, ids: Vec<String>) -> Result<()> {
        crate::features::vault::repository::dismiss_vault_conflicts(&self.database, &ids).await
    }
}
