use super::*;
use crate::features::learning::pack_repository::{
    DestinationPicker, LearningPackRepository, PACK_EXTENSION,
};
use async_trait::async_trait;
use sourcework_core::shared::error::{AppError, Result as AppResult};
use std::path::PathBuf;
use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt;

/// The pack workspace lives under the app data directory; the state is
/// only the construction site, never threaded through the repository.
fn pack_repository(state: &LearningState) -> LearningPackRepository {
    let data_dir = state.data_dir();
    LearningPackRepository::new(
        state.database().clone(),
        data_dir.join("learning-packs"),
        data_dir.to_path_buf(),
    )
}

/// The native dialogs behind `DestinationPicker`. Destinations outside the
/// app's folder are chosen here, never passed in by the webview, so export
/// cannot become an arbitrary write. Same rule as the backup archive's
/// destination.
struct NativeDialogs<R: Runtime> {
    app: AppHandle<R>,
}

fn dialog_failed(error: tokio::task::JoinError) -> AppError {
    AppError::InternalError(format!("The file dialog stopped unexpectedly: {error}"))
}

#[async_trait]
impl<R: Runtime> DestinationPicker for NativeDialogs<R> {
    async fn pick_file(&self, suggested_file_name: &str) -> AppResult<Option<PathBuf>> {
        let (app, suggested) = (self.app.clone(), suggested_file_name.to_owned());
        tokio::task::spawn_blocking(move || {
            app.dialog()
                .file()
                .set_title("Save course")
                .set_file_name(suggested)
                .add_filter("Sourcework course", &[PACK_EXTENSION])
                .blocking_save_file()
                .and_then(|picked| picked.into_path().ok())
        })
        .await
        .map_err(dialog_failed)
    }

    async fn pick_folder(&self) -> AppResult<Option<PathBuf>> {
        let app = self.app.clone();
        tokio::task::spawn_blocking(move || {
            app.dialog()
                .file()
                .set_title("Choose a folder for your courses")
                .blocking_pick_folder()
                .and_then(|picked| picked.into_path().ok())
        })
        .await
        .map_err(dialog_failed)
    }
}

#[tauri::command]
#[specta::specta]
pub async fn get_learning_portability_workspace(
    program_id: String,
    state: State<'_, LearningState>,
) -> Result<LearningPortabilityWorkspaceDto, ApiError> {
    pack_repository(&state)
        .workspace(&program_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn export_learning_pack(
    request: ExportLearningPackRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningPortabilityWorkspaceDto, ApiError> {
    pack_repository(&state)
        .export(&request)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn preview_learning_pack_import(
    request: PreviewLearningPackImportRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningPortabilityWorkspaceDto, ApiError> {
    let data_dir = state.data_dir();
    let managed_dir = data_dir.join("learning-packs");
    let source = std::path::Path::new(&request.source_path);
    let in_managed =
        sourcework_core::shared::fs::confinement::confine_to_root(&managed_dir, source).is_ok();
    if !in_managed {
        sourcework_core::shared::fs::confinement::reject_sensitive_path(source, Some(data_dir))
            .map_err(ApiError::from)?;
    }
    pack_repository(&state)
        .preview(&request)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn apply_learning_pack_import(
    request: ApplyLearningPackImportRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningPortabilityWorkspaceDto, ApiError> {
    pack_repository(&state)
        .apply(&request)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_learning_pack_import_preview(
    request: CancelLearningPackImportPreviewRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningPortabilityWorkspaceDto, ApiError> {
    pack_repository(&state)
        .cancel(&request)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn save_learning_pack_as<R: Runtime>(
    app: AppHandle<R>,
    request: ExportLearningPackRequestDto,
    state: State<'_, LearningState>,
) -> Result<SaveLearningPackAsResultDto, ApiError> {
    pack_repository(&state)
        .save_as(&request, &NativeDialogs { app })
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn export_all_learning_packs<R: Runtime>(
    app: AppHandle<R>,
    request: ExportAllLearningPacksRequestDto,
    state: State<'_, LearningState>,
) -> Result<ExportAllLearningPacksResultDto, ApiError> {
    pack_repository(&state)
        .export_all(&request, &NativeDialogs { app })
        .await
        .map_err(ApiError::from)
}
