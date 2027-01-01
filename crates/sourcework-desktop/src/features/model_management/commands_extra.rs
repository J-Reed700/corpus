//! Model Management Commands
//!
//! Commands for managing downloaded models and chat model selection.
//!
//! # Gateway Pattern
//!
//! All commands are routed through the Gateway pattern which provides async dispatch.
//! The `*_impl` functions are the async implementations called by the gateway.
//!
//! Async functions store their state on the heap (in Future objects), not the stack.
//! Deep async call chains don't cause stack overflow - that's the whole point of async.

use crate::features::model_management::use_cases::{
    CheckIsDownloadedUseCase, DeleteDownloadedModelUseCase, GetActiveChatModelUseCase,
    GetActiveEmbeddingModelUseCase, GetDownloadedModelsWithMetadataUseCase,
    SetActiveChatModelUseCase, SetActiveEmbeddingModelUseCase, SetActiveUtilityModelUseCase,
};
use crate::features::model_management::use_cases::{
    ClearActiveChatModelUseCase, ClearActiveEmbeddingModelUseCase,
};
use crate::interfaces::di::states::ModelManagementState;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sourcework_core::application::contracts::settings::LocalModelConfigDto;
use sourcework_core::application::ports::llm_port::InvalidationCause;
use sourcework_core::application::ports::ModelFileInspector;
use sourcework_core::domain::models::curated::chat_model_vision;
use sourcework_core::domain::models::downloaded::{DownloadedModel, ModelLocation};
use sourcework_core::domain::models::metadata::ModelType;
use sourcework_core::domain::models::model_ref::ModelRef;
use sourcework_core::domain::models::vision::VisionGeometry;
use sourcework_core::domain::repositories::DownloadedModelRepository;
use sourcework_core::shared::error::AppError;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use tokio::task;
use tracing::{debug, error, info, warn};

mod active_models;
mod external_models;
mod warm_up;

pub use active_models::{
    clear_active_chat_model_impl, clear_active_embedding_model_impl,
    clear_active_utility_model_impl, get_active_chat_model_typed, get_active_embedding_model_typed,
    set_active_chat_model_impl, set_active_embedding_model_impl, set_active_utility_model_impl,
};
use external_models::sync_external_model_directories;
pub use warm_up::{
    unload_local_model_impl, warm_up_active_chat_model_impl, warm_up_active_utility_model_impl,
    warm_up_learning_model_impl,
};

/// Response for get_models_with_metadata command
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
pub struct DownloadedModelResponse {
    pub id: String,
    pub model_name: String,
    pub model_id: String,
    pub file_path: String,
    pub file_size_bytes: i64,
    pub model_type: String,
    pub downloaded_at: String,
    pub last_used_at: Option<String>,
    pub use_count: i64,
    pub is_active_for_chat: bool,
    pub is_active_for_embedding: bool,
    pub is_active_for_utility: bool,
    pub backend: String,
    #[serde(default)]
    pub trained_context_length: Option<u32>,
    /// Whether the GGUF's chat template declares tool calling.
    #[serde(default)]
    pub supports_tool_calling: Option<bool>,
    /// The context window saved for this model in Settings; `None` loads it
    /// at the largest window that fits, up to its trained length.
    #[serde(default)]
    pub configured_context_length: Option<u32>,
    /// The largest window, up to its trained length, this model fits this
    /// machine's memory at now, beside the other models loaded. Shown as a
    /// warning beside a larger saved window, which it never changes; the
    /// window a model with none saved loads with. `None` when the machine
    /// does not report its memory or the header cannot say.
    #[serde(default)]
    pub fits_context_length: Option<u32>,
    /// The same, with the KV cache quantized to q8_0.
    #[serde(default)]
    pub fits_context_length_with_kv_quantization: Option<u32>,
    /// The catalog's vision projector for this model, when it has one.
    #[serde(default)]
    pub vision: Option<DownloadedVisionDto>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[specta(optional)]
    pub metadata: Option<serde_json::Value>,
}

/// A downloaded model's vision projector: whether it is on disk, whether the
/// user lets the model see, and what it costs to fetch.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
pub struct DownloadedVisionDto {
    /// The whole projector file is beside the weights.
    pub projector_downloaded: bool,
    /// Vision is on for this model: unless switched off, once downloaded.
    pub enabled: bool,
    /// How the model's encoder resizes and charges for a picture.
    pub geometry: VisionGeometry,
    /// The projector download's size, in bytes.
    pub projector_bytes: u64,
    /// Where the projector file lives, as `to_string_lossy()` of the path the
    /// projector download is started with. It equals that download's
    /// `destination`, so the UI can find the download in the list.
    pub projector_path: String,
}

/// A model loaded right now, for diagnostics.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
pub struct LoadedModelDto {
    pub model: ModelRef,
    pub provider: String,
    pub context_tokens: u32,
    /// Turns and jobs holding it now.
    pub in_flight: u32,
    /// Who holds it: a role and the conversation or job it serves.
    pub pinned_by: Vec<String>,
    pub loaded_at: String,
    pub last_used_at: String,
    pub gpu_bytes: Option<u64>,
    /// Why it runs degraded (on CPU), when it does.
    pub degraded: Option<String>,
}

/// The last learning work refused because the Learning model's window was
/// too small, while that model has not covered the window since. Settings →
/// Models & AI → Models & Roles shows it beside the model that holds the Learning role.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
pub struct LearningWindowShortfallDto {
    pub model: ModelRef,
    /// The window the refused work needed, in tokens.
    pub needed_tokens: u32,
    /// The window the model had, in tokens.
    pub window_tokens: u32,
    /// Whether that window was the one saved for the model in Settings →
    /// Models & AI → Models & Roles, rather than the one it was trained for or its server reports.
    pub window_is_saved: bool,
}

/// What describing a downloaded model reads besides its row: its file's
/// header, and the context window saved for it in Settings.
pub struct ModelFacts {
    inspector: Arc<dyn ModelFileInspector>,
    configs: BTreeMap<String, LocalModelConfigDto>,
}

impl ModelFacts {
    /// Settings that cannot be read leave every model's window at Auto.
    pub async fn read(state: &ModelManagementState) -> Self {
        let configs = match state.get_settings_use_case.execute().await {
            Ok(settings) => settings.llm.local_model_configs,
            Err(error) => {
                warn!(%error, "Settings unreadable; listing models without their saved windows");
                BTreeMap::new()
            }
        };
        Self {
            inspector: state.model_file_inspector(),
            configs,
        }
    }
}

impl DownloadedModelResponse {
    /// Maps a stored model, reading a local file's header for its trained
    /// context length and whether it can call tools.
    pub fn from_model(model: DownloadedModel, facts: &ModelFacts) -> Self {
        let file_path = model
            .loadable_path()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let is_local = model.location().is_local();
        let backend = if is_local { "local" } else { "ollama" };
        let header = (is_local && !file_path.is_empty()).then(|| Path::new(&file_path));
        let trained_context_length =
            header.and_then(|path| facts.inspector.trained_context_length(path));
        let supports_tool_calling =
            header.and_then(|path| facts.inspector.supports_tool_calling(path));
        let config = facts.configs.get(model.model_id());
        let configured_context_length = config.and_then(|config| config.context_length);
        // From the model's own loadable path, as the projector download is, so
        // `projector_path` is byte-identical to that download's destination.
        let vision = model
            .loadable_path()
            .filter(|_| header.is_some())
            .and_then(chat_model_vision)
            .map(|vision| {
                // repository-barrier-allow: the projector is a sibling file the model record does not list; its full size is what makes it usable.
                let on_disk =
                    std::fs::metadata(&vision.projector_path).map_or(0, |file| file.len());
                DownloadedVisionDto {
                    projector_downloaded: vision.is_complete(on_disk),
                    enabled: config.is_none_or(|config| config.vision != Some(false)),
                    geometry: vision.geometry,
                    projector_bytes: vision.projector.size_bytes,
                    projector_path: vision.projector_path.to_string_lossy().into_owned(),
                }
            });
        Self {
            id: model.id().to_string(),
            model_name: model.model_name().to_string(),
            model_id: model.model_id().to_string(),
            file_path,
            file_size_bytes: model.file_size_bytes(),
            model_type: model.model_type().to_db_string().to_string(),
            downloaded_at: model.downloaded_at().to_rfc3339(),
            last_used_at: model.last_used_at().map(|dt| dt.to_rfc3339()),
            use_count: model.use_count(),
            is_active_for_chat: model.is_active_for_chat(),
            is_active_for_embedding: model.is_active_for_embedding(),
            is_active_for_utility: model.is_active_for_utility(),
            backend: backend.to_string(),
            trained_context_length,
            supports_tool_calling,
            configured_context_length,
            fits_context_length: None,
            fits_context_length_with_kv_quantization: None,
            vision,
            metadata: model.metadata().cloned(),
        }
    }
}

/// Get all downloaded models with metadata
///
/// Returns list of all models that have been downloaded, with full metadata.
/// Called by gateway - async dispatch.
pub async fn get_models_with_metadata_typed(
    state: &ModelManagementState,
) -> Result<Vec<DownloadedModelResponse>, AppError> {
    info!("Command: get_models_with_metadata - ENTRY");

    let repository = Arc::clone(&state.downloaded_models);

    if let Err(e) = sync_external_model_directories(state, repository.as_ref()).await {
        warn!(error = %e, "External model directory sync failed");
    }

    let use_case = GetDownloadedModelsWithMetadataUseCase::new(repository);

    match use_case.execute().await {
        Ok(models) => {
            let facts = ModelFacts::read(state).await;
            let mut response: Vec<DownloadedModelResponse> = models
                .into_iter()
                .map(|m| DownloadedModelResponse::from_model(m, &facts))
                .collect();
            for model in &mut response {
                if model.backend != "local" || model.file_path.is_empty() {
                    continue;
                }
                let fit = state.context_fit(Path::new(&model.file_path)).await;
                model.fits_context_length = fit.tokens;
                model.fits_context_length_with_kv_quantization = fit.tokens_with_kv_quantization;
            }

            info!(count = response.len(), "Retrieved downloaded models");
            Ok(response)
        }
        Err(e) => {
            error!(error = %e, "Failed to get downloaded models");
            Err(e)
        }
    }
}

/// Check if a model is already downloaded
///
/// Returns true if the model exists in the downloaded models table.
/// Called by gateway - async dispatch.
pub async fn is_model_already_downloaded_impl(
    state: &ModelManagementState,
    model_id: &str,
) -> Result<bool, AppError> {
    let repository = Arc::clone(&state.downloaded_models);
    let validated_model_id = state
        .security_context
        .input_validator()
        .validate_model_name(model_id)?;

    let use_case = CheckIsDownloadedUseCase::new(repository);
    use_case.execute(&validated_model_id).await
}

/// Delete a downloaded model and optionally its file
///
/// Removes the model record from database and optionally deletes the file from filesystem.
/// Called by gateway - async dispatch.
pub async fn delete_downloaded_model_and_file_impl(
    state: &ModelManagementState,
    model_id: &str,
    delete_file: bool,
) -> Result<(), AppError> {
    let repository = Arc::clone(&state.downloaded_models);

    if model_id.trim().is_empty() {
        return Err(AppError::InvalidInput(
            "Model ID cannot be empty".to_string(),
        ));
    }

    let deleted = repository.find_by_id(model_id).await?;
    if let Some(ref model) = deleted {
        if model.is_active_for_chat()
            || model.is_active_for_embedding()
            || model.is_active_for_utility()
        {
            return Err(AppError::InvalidInput(format!(
                "Cannot delete model with id '{}': it is currently active. Deactivate it first.",
                model_id
            )));
        }

        // Unload in-memory weights / sidecars for this inactive model BEFORE
        // deleting files on disk so stale VRAM/RAM weights are released and
        // Windows file-sharing locks do not block removal. Active models are
        // rejected above (and atomically in `delete_if_not_active`), and
        // inactive embedding models are not bound to the live
        // `embedding_runtime` or `runtime_index`, so we never tear down the
        // active embedding runtime here.
        match model.model_type() {
            ModelType::Speech => {
                state.speech.unload().await;
            }
            ModelType::Transcription => {
                state.transcription_port.unload().await;
            }
            ModelType::Reranker => {
                state.reranker.release().await;
            }
            ModelType::TextEmbeddings => {}
            ModelType::LanguageModel | ModelType::Vision => {
                state.invalidate_llm_instances(InvalidationCause::ModelDeleted {
                    model_id: model.model_id().to_owned(),
                });
            }
        }
    }

    let use_case = DeleteDownloadedModelUseCase::new(repository);

    match use_case.execute(model_id, delete_file).await {
        Ok(()) => {
            info!(id = %model_id, file_deleted = delete_file, "Downloaded model deleted");
            Ok(())
        }
        Err(e) => {
            error!(error = %e, id = %model_id, "Failed to delete downloaded model");
            Err(e)
        }
    }
}

#[cfg(test)]
mod delete_tests {
    use super::*;
    use crate::tests::common::setup_test_container;
    use sourcework_core::domain::value_objects::ArtifactIdentity;
    use tempfile::tempdir;

    fn write_model_file(dir: &Path, model_id: &str) -> PathBuf {
        let model_dir = dir.join("models").join(model_id);
        std::fs::create_dir_all(&model_dir).expect("create model dir");
        let path = model_dir.join("model.gguf");
        std::fs::write(&path, b"weights").expect("write model weights");
        path
    }

    #[tokio::test]
    async fn rejects_deleting_active_embedding_model_without_tearing_down_runtime() {
        let container = setup_test_container().await.expect("test container");
        let state = ModelManagementState::from_container(&container);
        let dir = tempdir().expect("temp dir");
        let path = write_model_file(dir.path(), "active-embed-model");

        let model = DownloadedModel::new_with_catalog(
            "row-active-embed".to_string(),
            "Active Embed".to_string(),
            "active-embed-model".to_string(),
            ModelLocation::LocalFile { path: path.clone() },
            7,
            "bert".to_string(),
            None,
            |_| Some(ModelType::TextEmbeddings),
        )
        .expect("construct model");
        assert_eq!(model.model_type(), ModelType::TextEmbeddings);
        container
            .downloaded_models()
            .save(&model)
            .await
            .expect("save model");
        let identity = ArtifactIdentity::from_digest(&[1; 32]);
        container
            .active_models()
            .set_active_embedding_model(model.model_id(), Some(&identity))
            .await
            .expect("activate embedding model");

        let generation_before = state.query_cache.generation();

        let err = delete_downloaded_model_and_file_impl(&state, "row-active-embed", true)
            .await
            .expect_err("active embedding model must not be deletable");

        assert!(
            matches!(err, AppError::InvalidInput(ref msg) if msg.contains("currently active")),
            "unexpected error: {err:?}"
        );
        assert_eq!(
            state.query_cache.generation(),
            generation_before,
            "query cache must not be invalidated when active model deletion is rejected"
        );
        assert!(path.exists(), "weights must survive rejected delete");
        assert!(
            container
                .downloaded_models()
                .find_by_id("row-active-embed")
                .await
                .expect("query")
                .is_some(),
            "record must survive rejected delete"
        );
    }

    #[tokio::test]
    async fn deletes_inactive_embedding_model_without_invalidating_active_runtime() {
        let container = setup_test_container().await.expect("test container");
        let state = ModelManagementState::from_container(&container);
        let dir = tempdir().expect("temp dir");
        let path = write_model_file(dir.path(), "inactive-embed-model");

        let model = DownloadedModel::new_with_catalog(
            "row-inactive-embed".to_string(),
            "Inactive Embed".to_string(),
            "inactive-embed-model".to_string(),
            ModelLocation::LocalFile { path: path.clone() },
            7,
            "bert".to_string(),
            None,
            |_| Some(ModelType::TextEmbeddings),
        )
        .expect("construct model");
        assert_eq!(model.model_type(), ModelType::TextEmbeddings);
        container
            .downloaded_models()
            .save(&model)
            .await
            .expect("save model");

        let generation_before = state.query_cache.generation();

        delete_downloaded_model_and_file_impl(&state, "row-inactive-embed", true)
            .await
            .expect("inactive embedding model should delete");

        assert_eq!(
            state.query_cache.generation(),
            generation_before,
            "deleting an inactive embedding model must not invalidate the live query cache"
        );
        assert!(!path.exists(), "weights should be removed from disk");
        assert!(
            container
                .downloaded_models()
                .find_by_id("row-inactive-embed")
                .await
                .expect("query")
                .is_none(),
            "record should be removed"
        );
    }

    #[tokio::test]
    async fn rejects_deleting_active_chat_or_utility_model() {
        let container = setup_test_container().await.expect("test container");
        let state = ModelManagementState::from_container(&container);
        let dir = tempdir().expect("temp dir");

        let chat_path = write_model_file(dir.path(), "active-chat-model");
        let chat = DownloadedModel::new(
            "row-active-chat".to_string(),
            "Active Chat".to_string(),
            "active-chat-model".to_string(),
            ModelLocation::LocalFile {
                path: chat_path.clone(),
            },
            7,
            "llama".to_string(),
            None,
        )
        .expect("construct chat model");
        container
            .downloaded_models()
            .save(&chat)
            .await
            .expect("save chat model");
        container
            .active_models()
            .set_active_chat_model(chat.model_id())
            .await
            .expect("activate chat model");

        let chat_err = delete_downloaded_model_and_file_impl(&state, "row-active-chat", true)
            .await
            .expect_err("active chat model must not be deletable");
        assert!(
            matches!(chat_err, AppError::InvalidInput(ref msg) if msg.contains("currently active")),
            "unexpected chat error: {chat_err:?}"
        );
        assert!(chat_path.exists());

        let util_path = write_model_file(dir.path(), "active-util-model");
        let util = DownloadedModel::new(
            "row-active-util".to_string(),
            "Active Utility".to_string(),
            "active-util-model".to_string(),
            ModelLocation::LocalFile {
                path: util_path.clone(),
            },
            7,
            "llama".to_string(),
            None,
        )
        .expect("construct utility model");
        container
            .downloaded_models()
            .save(&util)
            .await
            .expect("save utility model");
        container
            .active_models()
            .set_active_utility_model(util.model_id())
            .await
            .expect("activate utility model");

        let util_err = delete_downloaded_model_and_file_impl(&state, "row-active-util", true)
            .await
            .expect_err("active utility model must not be deletable");
        assert!(
            matches!(util_err, AppError::InvalidInput(ref msg) if msg.contains("currently active")),
            "unexpected utility error: {util_err:?}"
        );
        assert!(util_path.exists());
    }
}
