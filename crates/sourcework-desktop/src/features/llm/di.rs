//! LLM / model-management feature dependency injection.

use crate::features::llm::engine::sidecar_manager::{SidecarRegistry, SidecarRuntime};
use crate::features::llm::engine::system::BackendDevices;
use crate::features::llm::instances::SidecarBudget;
use crate::features::llm::loading::ModelLoader;
use crate::features::llm::warmup::{
    RoleWarmupDto, WarmupBoard, WarmupEventSink, WarmupOutcome, WarmupRole, WarmupTicket,
};
use std::sync::Arc;

use crate::features::llm::use_cases::{
    CheckModelDownloadedUseCase, DeleteModelUseCase, DownloadModelUseCase,
    GetAvailableModelsUseCase, GetModelPathUseCase, GetSystemCapabilitiesUseCase,
    ListDownloadedModelsUseCase,
};
use crate::infrastructure::adapters::fs::tokio_checksum::TokioChecksumAdapter;
use crate::infrastructure::adapters::fs::TokioFileSystemAdapter;
use crate::infrastructure::adapters::system_info::SystemInfoAdapter;
use crate::infrastructure::file_system::FileSystemAdapter;
use crate::interfaces::di::Container;
use sourcework_core::application::ports::download_manager::DownloadManager;
use sourcework_core::application::ports::llm_port::OptionalLlmLoader;
use sourcework_core::application::ports::{
    CredentialsPort, FileSystemPort, LLMPort, ModelCatalogPort, ModelStoragePort, SystemInfoPort,
};
use sourcework_core::domain::conversation::ChatModelChoice;
use sourcework_core::domain::ports::file_access::{ChecksumService, FileSystemAccess};
use sourcework_core::domain::repositories::downloaded_model_repository::DownloadedModelRepository as DownloadedModelRepositoryPort;
use sourcework_core::shared::error::{AppError, Result};
use sourcework_core::shared::persistence::Database;
use sourcework_core::shared::runtime::until_cancelled;

mod roles;

pub(crate) use roles::{ModelRequest, ModelSelection, RoleModels};

#[derive(Clone)]
pub struct LlmDi {
    pub get_system_capabilities_use_case: Arc<GetSystemCapabilitiesUseCase>,
    pub get_available_models_use_case: Arc<GetAvailableModelsUseCase>,
    pub check_model_downloaded_use_case: Arc<CheckModelDownloadedUseCase>,
    pub get_model_path_use_case: Arc<GetModelPathUseCase>,
    pub download_model_use_case: Arc<DownloadModelUseCase>,
    pub delete_model_use_case: Arc<DeleteModelUseCase>,
    pub list_models_use_case: Arc<ListDownloadedModelsUseCase>,
}

/// The ports the model use cases run on. The composition root builds the
/// downloaded-model store, the catalog and the one download manager, and
/// shares them with everything else that needs them.
pub struct LlmPorts {
    pub model_storage: Arc<dyn ModelStoragePort>,
    pub downloaded_models: Arc<dyn DownloadedModelRepositoryPort>,
    pub download_manager: Arc<dyn DownloadManager>,
    pub model_catalog: Arc<dyn ModelCatalogPort>,
}

pub fn build(
    database: Database,
    credentials: Arc<dyn CredentialsPort>,
    backend_devices: Arc<BackendDevices>,
    ports: LlmPorts,
) -> LlmDi {
    let LlmPorts {
        model_storage,
        downloaded_models,
        download_manager,
        model_catalog,
    } = ports;

    let system_info = Arc::new(SystemInfoAdapter::new(backend_devices)) as Arc<dyn SystemInfoPort>;

    let file_system = Arc::new(FileSystemAdapter::new()) as Arc<dyn FileSystemPort>;
    let checksum_service = Arc::new(TokioChecksumAdapter) as Arc<dyn ChecksumService>;
    let file_system_access = Arc::new(TokioFileSystemAdapter) as Arc<dyn FileSystemAccess>;

    let get_system_capabilities_use_case = Arc::new(GetSystemCapabilitiesUseCase::new(system_info));
    let get_available_models_use_case =
        Arc::new(GetAvailableModelsUseCase::new(model_catalog.clone()));
    let check_model_downloaded_use_case =
        Arc::new(CheckModelDownloadedUseCase::new(model_storage.clone()));
    let get_model_path_use_case = Arc::new(GetModelPathUseCase::new(
        check_model_downloaded_use_case.clone(),
        model_storage.clone(),
    ));
    let download_model_use_case = Arc::new(DownloadModelUseCase::new(
        model_catalog,
        model_storage.clone(),
        download_manager,
        file_system,
        credentials,
        checksum_service,
        file_system_access,
        database,
    ));
    let delete_model_use_case = Arc::new(DeleteModelUseCase::new(
        model_storage.clone(),
        downloaded_models,
    ));
    let list_models_use_case = Arc::new(ListDownloadedModelsUseCase::new(model_storage));

    LlmDi {
        get_system_capabilities_use_case,
        get_available_models_use_case,
        check_model_downloaded_use_case,
        get_model_path_use_case,
        download_model_use_case,
        delete_model_use_case,
        list_models_use_case,
    }
}

/// Extracts the [`SidecarRuntime`] handles managed on `app`.
pub fn sidecar_runtime_from_app(app: &tauri::AppHandle) -> SidecarRuntime {
    use tauri::Manager;
    let registry = app
        .try_state::<Arc<SidecarRegistry>>()
        .map(|state| Arc::clone(&*state));
    let background = app
        .try_state::<Arc<sourcework_core::shared::runtime::background::BackgroundTasks>>()
        .map(|state| Arc::clone(&*state));
    SidecarRuntime::new(registry, background)
}

struct TauriWarmupEventSink(tauri::AppHandle);

impl WarmupEventSink for TauriWarmupEventSink {
    fn emit(&self, status: &RoleWarmupDto) {
        use tauri::Emitter;
        if let Err(e) = self.0.emit("model:warmup-status", status) {
            tracing::warn!(
                role = status.role.as_str(),
                phase = ?status.phase,
                error = %e,
                "Failed to emit warmup status event"
            );
        }
    }
}

/// Records a warm-up of `role` on `warmups` and announces it through
/// `app_handle` when present; the returned ticket finishes it.
pub(crate) fn begin_warmup_with(
    warmups: &Arc<WarmupBoard>,
    app_handle: Option<tauri::AppHandle>,
    role: WarmupRole,
) -> WarmupTicket {
    let sink =
        app_handle.map(|app| Arc::new(TauriWarmupEventSink(app)) as Arc<dyn WarmupEventSink>);
    WarmupTicket::begin(Arc::clone(warmups), sink, role)
}

/// LLM's registrar surface on `Container`.
///
/// Which model each role runs on, the loaded instances and their
/// invalidation live here; the `Container` only owns the instances and the
/// `AppHandle` that the sidecar runtime handles and warm-up events come from.
impl Container {
    /// Returns the stored AppHandle, if any.
    fn app_handle(&self) -> Option<tauri::AppHandle> {
        self.runtime().app_handle.clone()
    }

    pub(crate) fn sidecar_runtime(&self) -> Option<SidecarRuntime> {
        self.runtime()
            .app_handle
            .as_ref()
            .map(sidecar_runtime_from_app)
    }

    fn model_loader(&self) -> ModelLoader {
        ModelLoader::new(
            self.ai.downloaded_models(),
            self.ai.active_models(),
            self.sidecar_runtime(),
            self.engines().llm_runtime.clone(),
            self.credentials(),
        )
    }

    pub(crate) fn role_models(&self) -> RoleModels {
        RoleModels {
            instances: Arc::clone(&self.engines().llm_instances),
            loader: Arc::new(self.model_loader()),
            budget: Arc::new(SidecarBudget::new(
                self.sidecar_runtime(),
                self.engines().llm_runtime.clone(),
            )),
            settings: Arc::clone(self.system.settings_repo()),
        }
    }

    /// Get the utility LLM if one is configured.
    pub async fn get_or_load_utility_llm(&self) -> Result<Option<Arc<dyn LLMPort>>> {
        (self.utility_llm_loader())().await
    }

    /// Bind only the dependencies needed by lazy utility-model consumers.
    pub(crate) fn utility_llm_loader(&self) -> OptionalLlmLoader {
        let models = self.role_models();
        Arc::new(move || {
            let models = models.clone();
            Box::pin(async move { models.utility_llm().await })
        })
    }

    /// Records a warm-up of `role` on the board and announces it; the ticket
    /// ends it.
    pub(crate) fn begin_warmup(&self, role: WarmupRole) -> WarmupTicket {
        begin_warmup_with(&self.engines().warmups, self.app_handle(), role)
    }

    /// Prewarms the embedding model only when pending background indexing or
    /// post-restore re-embedding work is waiting at boot.
    ///
    /// Otherwise, both the embedding `llama-server` (~0.5–1.5 GB RAM/VRAM) and
    /// binary preflight are deferred until first search, chat, indexing, or
    /// local-model demand so light sessions (e.g. journal editing) stay lean.
    pub fn prewarm_embedding_model(&self, app_handle: tauri::AppHandle) {
        use tauri::Manager;
        let background = self.core.background();
        let cancel = background.token();
        let data_dir = self.core.data_dir().to_path_buf();
        let jobs = Arc::clone(self.jobs());
        let devices = Arc::clone(&self.engines().llm_runtime.devices);
        let _ = background.spawn(async move {
            if cancel.is_cancelled() {
                return;
            }
            let reembed_marker =
                data_dir.join(sourcework_core::shared::constants::REEMBED_MARKER_FILE);
            let needs_reembed = tokio::fs::try_exists(&reembed_marker)
                .await
                .unwrap_or(false);
            let has_pending_jobs = jobs
                .store()
                .has_pending_or_running()
                .await
                .unwrap_or(false);
            if !needs_reembed && !has_pending_jobs {
                tracing::debug!(
                    "prewarm: no pending indexing/re-embed work; deferring embedding server until first demand"
                );
                return;
            }
            let Some(container) = app_handle.try_state::<Container>() else {
                tracing::warn!("prewarm: Container not in Tauri state yet");
                return;
            };
            let sidecar_runtime = sidecar_runtime_from_app(&app_handle);
            crate::features::llm::engine::sidecar_manager::spawn_binary_preflight(
                &sidecar_runtime,
                devices,
                container.core.background(),
            );
            let ticket = container.begin_warmup(WarmupRole::Embedding);
            let started = std::time::Instant::now();
            // Cancellation stops the prewarm waiter. Any sidecar whose
            // startup already crossed the process boundary is still
            // registered with SidecarRegistry, whose closed admission
            // kills late registrations during shutdown.
            let Some(loaded) = until_cancelled(&cancel, container.get_or_load_embedding()).await
            else {
                return;
            };
            if cancel.is_cancelled() {
                return;
            }
            let elapsed_ms = started.elapsed().as_millis() as u64;
            let role = WarmupRole::Embedding.as_str();
            let outcome = match loaded {
                Ok(_) => WarmupOutcome::Ready { degraded: None },
                Err(error) => WarmupOutcome::from_load_error(error),
            };
            match &outcome {
                WarmupOutcome::Ready { .. } => {
                    tracing::info!(role, elapsed_ms, "prewarm: ready")
                }
                WarmupOutcome::Skipped => {
                    tracing::info!(role, "prewarm: no active model — skipped")
                }
                WarmupOutcome::Failed(msg) => {
                    tracing::warn!(role, error = %msg, "prewarm: failed")
                }
            }
            ticket.finish(outcome);
        });
    }

    pub fn get_system_capabilities_use_case(&self) -> Arc<GetSystemCapabilitiesUseCase> {
        Arc::clone(self.ai.get_system_capabilities_use_case())
    }

    pub fn get_available_models_use_case(&self) -> Arc<GetAvailableModelsUseCase> {
        Arc::clone(self.ai.get_available_models_use_case())
    }

    pub fn check_model_downloaded_use_case(&self) -> Arc<CheckModelDownloadedUseCase> {
        Arc::clone(self.ai.check_model_downloaded_use_case())
    }

    pub fn get_model_path_use_case(&self) -> Arc<GetModelPathUseCase> {
        Arc::clone(self.ai.get_model_path_use_case())
    }

    pub fn download_model_use_case(&self) -> Arc<DownloadModelUseCase> {
        Arc::clone(self.ai.download_model_use_case())
    }

    pub fn list_models_use_case(&self) -> Arc<ListDownloadedModelsUseCase> {
        Arc::clone(self.ai.list_models_use_case())
    }
}

/// The chat's own model choice and its title, read from the row that holds
/// them. No choice is the Settings default, live.
pub(crate) async fn chat_model_choice(
    database: &Database,
    conversation_id: &str,
) -> Result<(ChatModelChoice, String)> {
    let (choice, title) = super::repository::chat_model_row(database, conversation_id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("Conversation {conversation_id} not found")))?;
    Ok((
        ChatModelChoice::from_column(conversation_id, choice.as_deref())?,
        title,
    ))
}
