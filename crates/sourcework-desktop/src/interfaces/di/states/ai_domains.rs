//! Narrow per-feature Tauri `State` structs for AI-heavy domains:
//! `ConversationState`, `LearningState`, and `ModelManagementState`.
//! Zero `Container` fields.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::features::conversation::chat::ports::{ChatModels, ChatRuntime};
use crate::features::conversation::memory::CompactionSlots;
use crate::features::conversation::ConversationServiceTrait;
use crate::features::embedding::llama_cpp::{EmbeddingServerStarter, LlamaEmbeddingService};
use crate::features::embedding::runtime::EmbeddingRuntime;
use crate::features::indexing::use_cases::DeleteDocumentUseCase;
use crate::features::learning::outline_draft::DraftRunRegistry;
use crate::features::learning::outline_progress::OutlineRunRegistry;
use crate::features::learning::practical_runs::PracticalRunRegistry;
use crate::features::learning::references::course_index::CourseIndexes;
use crate::features::llm::di::{
    begin_warmup_with, sidecar_runtime_from_app, ModelRequest, RoleModels,
};
use crate::features::llm::instances::{
    ContextFit, GpuBudget, LearningShortfall, LlmInstances, LoadedInstance, SidecarBudget,
};
use crate::features::llm::loading::LlmRuntime;
use crate::features::llm::warmup::{
    RoleWarmupDto, WarmupBoard, WarmupOutcome, WarmupRole, WarmupTicket,
};
use crate::features::model_management::cache_adapter::ModelCacheAdapter;
use crate::features::model_management::header_source::HuggingFaceHeaderSource;
use crate::features::model_management::machine_probe::SidecarMachineProfileProbe;
use crate::features::model_management::recommend::MachineProfileProbe;
use crate::features::search::engine::llama_reranker::LlamaReranker;
use crate::features::search::engine::vector_search::runtime_index::RuntimeVectorIndex;
use crate::features::search::query_cache::QueryCache;
use crate::features::settings::use_cases::GetSettingsUseCase;
use crate::features::speech::engine::KokoroSpeech;
use crate::features::summaries::di::{refresh_summary_tier_with, SummaryTier};
use crate::features::vault::writeback::{spawn_sync_workspace_note, VaultWriterHandle};
use crate::features::web::services::web::WebService;
use crate::infrastructure::persistence::repositories::workspace_notes::DailyNotesRepository;
use crate::infrastructure::security::SecurityContext;
use crate::interfaces::di::container::port_bindings::SqliteLinkedConversationArchive;
use crate::interfaces::di::{Container, DesktopChatRuntime};
use sourcework_core::application::contracts::active_models::ActiveModels as ActiveModelsContract;
use sourcework_core::application::contracts::notes::WorkspaceNoteDto;
use sourcework_core::application::ports::active_models::ActiveModels;
use sourcework_core::application::ports::document_scope::DocumentScopePort;
use sourcework_core::application::ports::llm_port::{
    InvalidationCause, ModelRequirements, ModelRole, PinnedModel,
};
use sourcework_core::application::ports::{
    ChatImagesPort, CredentialsPort, EmbeddingPort, HubSpokeTriggerPort, LLMPort,
    LibraryPassagesPort, ModelCatalogPort, ModelFileInspector, ReferenceSnapshotPort,
    SettingsRepositoryPort, SystemInfoPort, TranscriptionPort,
};
use sourcework_core::domain::models::downloaded::DownloadedModel;
use sourcework_core::domain::models::model_ref::ModelRef;
use sourcework_core::domain::repositories::DownloadedModelRepository;
use sourcework_core::domain::value_objects::ArtifactIdentity;
use sourcework_core::shared::error::{AppError, Result};
use sourcework_core::shared::runtime::background::BackgroundTasks;
use sourcework_runtime::edits::ContentEdits;
use sourcework_runtime::jobs::JobRuntime;
use sourcework_runtime::persistence::Database;

/// Narrow state for the `conversation` plugin and commands.
#[derive(Clone)]
pub struct ConversationState {
    pub runtime: Arc<DesktopChatRuntime>,
    pub database: Database,
    pub data_dir: PathBuf,
    pub conversation_service: Arc<dyn ConversationServiceTrait>,
    pub document_scope: Arc<dyn DocumentScopePort>,
    pub delete_document_use_case: Arc<DeleteDocumentUseCase>,
    pub compaction_slots: Arc<CompactionSlots>,
    pub chat_images: Arc<dyn ChatImagesPort>,
    pub hub_spoke_trigger: Arc<dyn HubSpokeTriggerPort>,
    pub jobs: Arc<JobRuntime>,
    pub security_context: Arc<SecurityContext>,
    pub get_settings_use_case: Arc<GetSettingsUseCase>,
    pub credentials: Arc<dyn CredentialsPort>,
    pub downloaded_models: Arc<dyn DownloadedModelRepository>,
}

impl ConversationState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            runtime: container.chat_runtime(),
            database: container.database().clone(),
            data_dir: container.core.data_dir().to_path_buf(),
            conversation_service: container.conversation_service(),
            document_scope: container.document_scope(),
            delete_document_use_case: container.delete_document_use_case(),
            compaction_slots: container.compaction_slots(),
            chat_images: container.chat_images(),
            hub_spoke_trigger: container.hub_spoke_trigger(),
            jobs: Arc::clone(container.jobs()),
            security_context: Arc::clone(container.security_context()),
            get_settings_use_case: container.get_settings_use_case(),
            credentials: container.credentials(),
            downloaded_models: container.downloaded_models(),
        }
    }

    pub fn chat_runtime(&self) -> &dyn ChatRuntime {
        self.runtime.as_ref()
    }

    pub fn share_runtime(&self) -> Arc<dyn ChatRuntime> {
        self.runtime.share()
    }

    pub async fn chat_llm_for(
        &self,
        conversation_id: &str,
        request_override: Option<&ModelRef>,
        requirements: ModelRequirements,
    ) -> Result<PinnedModel> {
        self.runtime
            .chat_llm_for(conversation_id, request_override, requirements)
            .await
    }
}

/// Narrow state for the `learning` plugin and all learning command modules.
#[derive(Clone)]
pub struct LearningState {
    pub database: Database,
    pub data_dir: PathBuf,
    pub background: Arc<BackgroundTasks>,
    pub jobs: Arc<JobRuntime>,
    pub content_edits: Arc<ContentEdits>,
    pub course_indexes: Option<Arc<CourseIndexes>>,
    pub draft_run_registry: Arc<DraftRunRegistry>,
    pub outline_run_registry: Arc<OutlineRunRegistry>,
    pub practical_run_registry: Arc<PracticalRunRegistry>,
    pub library_passages: Arc<dyn LibraryPassagesPort>,
    pub web_service: Arc<WebService>,
    pub reference_snapshots: Arc<dyn ReferenceSnapshotPort>,
    vault_writer: VaultWriterHandle,
    role_models: RoleModels,
    settings_repository: Arc<dyn SettingsRepositoryPort>,
    downloaded_models: Arc<dyn DownloadedModelRepository>,
    picked_pack_files: Arc<Mutex<HashSet<PathBuf>>>,
}

impl LearningState {
    pub fn from_container(container: &Container) -> Self {
        Self {
            database: container.database().clone(),
            data_dir: container.core.data_dir().to_path_buf(),
            background: Arc::clone(container.core.background()),
            jobs: Arc::clone(container.jobs()),
            content_edits: Arc::clone(container.content_edits()),
            course_indexes: container.course_indexes().cloned(),
            draft_run_registry: container.draft_run_registry(),
            outline_run_registry: container.outline_run_registry(),
            practical_run_registry: container.practical_run_registry(),
            library_passages: container.library_passages(),
            web_service: container.web_service(),
            reference_snapshots: container.reference_snapshots(),
            vault_writer: container.vault_writer().clone(),
            role_models: container.role_models(),
            settings_repository: Arc::clone(container.settings_repository()),
            downloaded_models: container.downloaded_models(),
            picked_pack_files: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    pub fn database(&self) -> &Database {
        &self.database
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// Records a canonical learning-pack path chosen via the Rust-side native
    /// OS file picker so `preview_learning_pack_import` may read it.
    pub fn authorize_picked_pack_file(&self, canonical: PathBuf) {
        self.picked_pack_files
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(canonical);
    }

    /// Whether `canonical` was chosen via the Rust-side native OS file picker
    /// in this session.
    pub fn is_picked_pack_file(&self, canonical: &Path) -> bool {
        self.picked_pack_files
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .contains(canonical)
    }

    pub fn background(&self) -> &Arc<BackgroundTasks> {
        &self.background
    }

    pub fn jobs(&self) -> &Arc<JobRuntime> {
        &self.jobs
    }

    pub fn content_edits(&self) -> &Arc<ContentEdits> {
        &self.content_edits
    }

    pub fn course_indexes(&self) -> Option<&Arc<CourseIndexes>> {
        self.course_indexes.as_ref()
    }

    pub fn draft_run_registry(&self) -> Arc<DraftRunRegistry> {
        Arc::clone(&self.draft_run_registry)
    }

    pub fn outline_run_registry(&self) -> Arc<OutlineRunRegistry> {
        Arc::clone(&self.outline_run_registry)
    }

    pub fn practical_run_registry(&self) -> Arc<PracticalRunRegistry> {
        Arc::clone(&self.practical_run_registry)
    }

    pub fn library_passages(&self) -> Arc<dyn LibraryPassagesPort> {
        Arc::clone(&self.library_passages)
    }

    pub fn web_service(&self) -> Arc<WebService> {
        Arc::clone(&self.web_service)
    }

    pub fn reference_snapshots(&self) -> Arc<dyn ReferenceSnapshotPort> {
        Arc::clone(&self.reference_snapshots)
    }

    pub fn sync_workspace_notes_to_vault(&self) {
        spawn_sync_workspace_note(&self.vault_writer);
    }

    pub async fn workspace_note(&self, note_id: &str) -> Result<WorkspaceNoteDto> {
        let repository = DailyNotesRepository::new(self.database.clone());
        let archive = SqliteLinkedConversationArchive::new(self.database.clone());
        crate::features::daily_notes::commands::hydrate_workspace_note(
            &repository,
            &archive,
            repository.get(note_id).await?,
        )
        .await
    }

    pub async fn learning_llm(&self, requirements: ModelRequirements) -> Result<PinnedModel> {
        self.role_models
            .llm_for(&ModelRequest::for_role(ModelRole::Learning, requirements))
            .await
    }

    pub async fn verifier_llm(&self, requirements: ModelRequirements) -> Result<PinnedModel> {
        self.role_models
            .llm_for(&ModelRequest::for_role(ModelRole::Verifier, requirements))
            .await
    }

    pub async fn verifier_model(&self) -> Result<Option<ModelRef>> {
        Ok(self
            .settings_repository
            .get_all()
            .await
            .map_err(|e| AppError::InvalidConfig(format!("Failed to load settings: {e}")))?
            .llm
            .verifier_model)
    }

    pub async fn learning_checker_name(&self) -> Result<Option<String>> {
        let settings = self.settings_repository.get_all().await?;
        match settings.llm.learning_model {
            None => Ok(None),
            Some(ModelRef::Local { model_id }) => Ok(self
                .downloaded_models
                .find_by_model_id(&model_id)
                .await?
                .and_then(|row| {
                    row.loadable_path().map(|path| {
                        Path::new(path)
                            .file_stem()
                            .and_then(|stem| stem.to_str())
                            .unwrap_or("local")
                            .to_owned()
                    })
                })),
            Some(
                ModelRef::Ollama { model }
                | ModelRef::LlamaCpp { model }
                | ModelRef::Cloud { model, .. },
            ) => Ok(Some(model)),
        }
    }
}

/// Narrow state for the `model_management` plugin and commands.
#[derive(Clone)]
pub struct ModelManagementState {
    pub database: Database,
    pub data_dir: PathBuf,
    pub models_path: PathBuf,
    pub active_models: Arc<dyn ActiveModels>,
    pub downloaded_models: Arc<dyn DownloadedModelRepository>,
    pub model_catalog: Arc<dyn ModelCatalogPort>,
    pub model_catalog_cache: Arc<ModelCacheAdapter>,
    pub get_settings_use_case: Arc<GetSettingsUseCase>,
    pub settings_repository: Arc<dyn SettingsRepositoryPort>,
    pub system_info: Arc<dyn SystemInfoPort>,
    pub security_context: Arc<SecurityContext>,
    role_models: RoleModels,
    llm_instances: Arc<LlmInstances>,
    llm_runtime: LlmRuntime,
    warmups: Arc<WarmupBoard>,
    app_handle: Option<tauri::AppHandle>,
    pub embedding_runtime: Arc<EmbeddingRuntime>,
    pub embedding_switch: Arc<tokio::sync::Mutex<()>>,
    embedding_starter: Arc<dyn EmbeddingServerStarter>,
    pub runtime_index: Arc<RuntimeVectorIndex>,
    pub reranker: Arc<LlamaReranker>,
    pub query_cache: Arc<QueryCache>,
    summary_tier: Arc<SummaryTier>,
    background: Arc<sourcework_core::shared::runtime::background::BackgroundTasks>,
    pub speech: Arc<KokoroSpeech>,
    pub transcription_port: Arc<dyn TranscriptionPort>,
}

impl ModelManagementState {
    pub fn from_container(container: &Container) -> Self {
        let engines = container.engines();
        Self {
            database: container.database().clone(),
            data_dir: container.core.data_dir().to_path_buf(),
            models_path: container.models_path(),
            active_models: container.active_models(),
            downloaded_models: container.downloaded_models(),
            model_catalog: container.model_catalog(),
            model_catalog_cache: container.model_catalog_cache(),
            get_settings_use_case: container.get_settings_use_case(),
            settings_repository: Arc::clone(container.settings_repository()),
            system_info: container.system_info(),
            security_context: Arc::clone(container.security_context()),
            role_models: container.role_models(),
            llm_instances: Arc::clone(&engines.llm_instances),
            llm_runtime: engines.llm_runtime.clone(),
            warmups: Arc::clone(&engines.warmups),
            app_handle: container.runtime().app_handle.clone(),
            embedding_runtime: Arc::clone(&engines.embedding_runtime),
            embedding_switch: Arc::clone(&engines.embedding_switch),
            embedding_starter: Arc::clone(&engines.embedding_starter),
            runtime_index: container.search.runtime_index(),
            reranker: container.reranker(),
            query_cache: Arc::clone(container.query_cache()),
            summary_tier: Arc::clone(container.summary_tier()),
            background: Arc::clone(container.core.background()),
            speech: container.speech(),
            transcription_port: container.transcription_port(),
        }
    }

    pub async fn default_and_utility_models(&self) -> Result<ActiveModelsContract> {
        self.role_models.active_models().await
    }

    pub async fn pinned_default_chat_llm(&self) -> Result<PinnedModel> {
        self.role_models
            .llm_for(&ModelRequest::default_chat())
            .await
    }

    pub async fn get_or_load_utility_llm(&self) -> Result<Option<Arc<dyn LLMPort>>> {
        self.role_models.utility_llm().await
    }

    pub async fn warm_up_learning_model(&self) -> Result<()> {
        let ticket = self.begin_warmup(WarmupRole::Learning);
        match self
            .role_models
            .llm_for(&ModelRequest::for_role(
                ModelRole::Learning,
                ModelRequirements::default(),
            ))
            .await
        {
            Ok(pinned) => {
                ticket.finish(WarmupOutcome::Ready {
                    degraded: pinned.degraded,
                });
                Ok(())
            }
            Err(error) => {
                let message = match &error {
                    AppError::AiModelsNotInstalled(message)
                    | AppError::InvalidConfig(message)
                    | AppError::WindowTooSmall(message)
                    | AppError::ModelLoadFailed(message)
                    | AppError::ServiceNotAvailable(message) => message.clone(),
                    _ => error.to_string(),
                };
                ticket.finish(WarmupOutcome::Failed(message));
                Err(error)
            }
        }
    }

    pub(crate) fn begin_warmup(&self, role: WarmupRole) -> WarmupTicket {
        begin_warmup_with(&self.warmups, self.app_handle.clone(), role)
    }

    pub(crate) async fn context_fit(&self, path: &Path) -> ContextFit {
        let sidecar = self.app_handle.as_ref().map(sidecar_runtime_from_app);
        SidecarBudget::new(sidecar, self.llm_runtime.clone())
            .context_fit(path)
            .await
    }

    pub fn invalidate_llm_instances(&self, cause: InvalidationCause) {
        self.llm_instances.invalidate(&cause);
    }

    pub(crate) fn loaded_models(&self) -> Vec<LoadedInstance> {
        self.llm_instances.snapshot()
    }

    pub(crate) fn unload_local_model(&self, model_id: &str) -> Result<bool> {
        self.llm_instances.unload_local_model(model_id)
    }

    pub(crate) fn learning_shortfall(&self) -> Option<LearningShortfall> {
        self.llm_instances.learning_shortfall()
    }

    pub(crate) fn warmup_snapshot(&self) -> Vec<RoleWarmupDto> {
        self.warmups.snapshot()
    }

    pub fn invalidate_embedding_cache(&self) {
        self.embedding_runtime.invalidate();
    }

    pub(crate) async fn open_embedding_for_activation(
        &self,
        model: &DownloadedModel,
        identity: ArtifactIdentity,
    ) -> Result<Box<dyn EmbeddingPort>> {
        let service =
            LlamaEmbeddingService::start(Arc::clone(&self.embedding_starter), model, identity)
                .await?;
        Ok(Box::new(service))
    }

    pub async fn refresh_summary_tier(&self) {
        refresh_summary_tier_with(
            self.settings_repository.as_ref(),
            self.app_handle.clone(),
            self.summary_tier.as_ref(),
            self.runtime_index.identity(),
        )
        .await;
    }

    /// Bind the vector index to the model just made active, then refresh what
    /// was built on the old one.
    ///
    /// The switch is saved, so it neither waits for this nor fails with it: a
    /// bind waits for running imports to pause. The first use of the model
    /// binds it too, before any search asks the index.
    pub fn bind_index_in_background(&self, model: Box<dyn EmbeddingPort>) {
        let runtime_index = Arc::clone(&self.runtime_index);
        let query_cache = Arc::clone(&self.query_cache);
        let settings_repository = Arc::clone(&self.settings_repository);
        let app_handle = self.app_handle.clone();
        let summary_tier = Arc::clone(&self.summary_tier);
        self.background.spawn(async move {
            if let Err(error) = runtime_index.bind_first(model.as_ref()).await {
                tracing::warn!(
                    %error,
                    "Could not bind the vector index to the new embedding model yet"
                );
                return;
            }
            query_cache.invalidate_corpus();
            refresh_summary_tier_with(
                settings_repository.as_ref(),
                app_handle,
                summary_tier.as_ref(),
                runtime_index.identity(),
            )
            .await;
        });
    }

    pub fn machine_profile_probe(&self) -> Arc<dyn MachineProfileProbe> {
        Arc::new(SidecarMachineProfileProbe::new(
            Arc::clone(&self.llm_runtime.devices),
            self.app_handle.clone(),
            self.models_path.clone(),
        ))
    }

    pub fn gguf_header_source(&self) -> Result<Arc<HuggingFaceHeaderSource>> {
        let cache = dirs::cache_dir()
            .map(|path| path.join("sourcework"))
            .unwrap_or_else(|| self.data_dir.join("cache"))
            .join("gguf-headers");
        HuggingFaceHeaderSource::new(cache).map(Arc::new)
    }

    pub fn model_file_inspector(&self) -> Arc<dyn ModelFileInspector> {
        Arc::new(crate::features::llm::engine::gguf_metadata::GgufFileInspector)
    }
}
