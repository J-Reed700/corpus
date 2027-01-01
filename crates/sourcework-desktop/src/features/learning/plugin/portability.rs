use super::*;
use crate::features::learning::pack_repository::{
    DestinationPicker, LearningPackRepository, PACK_EXTENSION,
};
use async_trait::async_trait;
use sourcework_core::shared::error::{AppError, Result as AppResult};
use std::path::{Path, PathBuf};
use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt;

/// Former course-pack extension retained for opening packs exported before the rebrand.
const LEGACY_PACK_EXTENSION: &str = "lattice-learning";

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

async fn canonicalize_pack_file(
    raw: &Path,
    managed_dir: PathBuf,
    data_dir: PathBuf,
) -> Result<(PathBuf, bool), ApiError> {
    let path = raw.to_path_buf();
    tokio::task::spawn_blocking(move || -> AppResult<(PathBuf, bool)> {
        // A managed folder that does not exist yet confines nothing, so the
        // path is then checked like any other.
        let in_managed_raw =
            sourcework_core::shared::fs::confinement::confine_to_root(&managed_dir, &path).is_ok();
        if !in_managed_raw {
            sourcework_core::shared::fs::confinement::reject_sensitive_path(
                &path,
                Some(&data_dir),
            )?;
        }
        let canonical = std::fs::canonicalize(&path).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                AppError::NotFound(format!("File not found: {}", path.display()))
            } else {
                AppError::InvalidInput(format!("Could not open {}: {error}", path.display()))
            }
        })?;
        let in_managed =
            sourcework_core::shared::fs::confinement::confine_to_root(&managed_dir, &canonical)
                .is_ok();
        if !in_managed {
            sourcework_core::shared::fs::confinement::reject_sensitive_path(
                &canonical,
                Some(&data_dir),
            )?;
        }
        Ok((canonical, in_managed))
    })
    .await
    .map_err(|error| {
        ApiError::from(AppError::InternalError(format!(
            "Learning pack path validation task failed: {error}"
        )))
    })?
    .map_err(ApiError::from)
}

async fn require_authorized_pack_file(
    state: &LearningState,
    raw: &str,
) -> Result<PathBuf, ApiError> {
    let data_dir = state.data_dir().to_path_buf();
    let managed_dir = data_dir.join("learning-packs");
    let path = PathBuf::from(raw.trim());
    let (canonical, in_managed) = match canonicalize_pack_file(&path, managed_dir, data_dir).await {
        Ok(resolved) => resolved,
        Err(err) if err.code == sourcework_core::shared::ipc::ErrorCode::SecurityViolation => {
            return Err(err);
        }
        Err(_) => {
            return Err(ApiError::from(AppError::PermissionDenied(
                "Choose a course file through the file picker before importing it.".to_string(),
            )));
        }
    };
    if !in_managed && !state.is_picked_pack_file(&canonical) {
        return Err(ApiError::from(AppError::PermissionDenied(
            "Choose a course file through the file picker before importing it.".to_string(),
        )));
    }
    Ok(canonical)
}

/// Opens the native OS file picker from Rust filtered to course pack files,
/// validates the chosen file against sensitive-path rules, authorizes it for
/// import in this session, and returns its canonical path (`None` when cancelled).
#[tauri::command]
#[specta::specta]
pub async fn pick_learning_pack_file<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, LearningState>,
) -> Result<Option<String>, ApiError> {
    let picked = tokio::task::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Choose a course file")
            .add_filter(
                "Sourcework course",
                &[PACK_EXTENSION, LEGACY_PACK_EXTENSION],
            )
            .blocking_pick_file()
            .and_then(|picked| picked.into_path().ok())
    })
    .await
    .map_err(|error| ApiError::from(dialog_failed(error)))?;

    let Some(picked_path) = picked else {
        return Ok(None);
    };
    let data_dir = state.data_dir().to_path_buf();
    let managed_dir = data_dir.join("learning-packs");
    let (canonical, _) = canonicalize_pack_file(&picked_path, managed_dir, data_dir).await?;
    state.authorize_picked_pack_file(canonical.clone());
    Ok(Some(canonical.to_string_lossy().into_owned()))
}

#[tauri::command]
#[specta::specta]
pub async fn preview_learning_pack_import(
    mut request: PreviewLearningPackImportRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningPortabilityWorkspaceDto, ApiError> {
    let canonical = require_authorized_pack_file(state.inner(), &request.source_path).await?;
    request.source_path = canonical.to_string_lossy().into_owned();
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::common::setup_test_container;
    use sourcework_core::shared::ipc::ErrorCode;

    #[tokio::test]
    async fn pack_import_authorization_enforces_picker_and_managed_dir_boundary() {
        let container = setup_test_container().await.expect("test container");
        let state = LearningState::from_container(&container);
        let outside_dir = tempfile::tempdir().unwrap();
        let outside_pack = outside_dir.path().join("course.sourcework-learning");
        std::fs::write(&outside_pack, b"pack").unwrap();

        // Unpicked file outside managed exports dir must fail with PermissionDenied.
        let unpicked_err = require_authorized_pack_file(&state, outside_pack.to_str().unwrap())
            .await
            .unwrap_err();
        assert_eq!(unpicked_err.code, ErrorCode::PermissionDenied);

        // Sensitive path inside app data dir (outside managed learning-packs) must fail with SecurityViolation.
        let sensitive = state.data_dir().join("sourcework.db");
        let sensitive_err = require_authorized_pack_file(&state, sensitive.to_str().unwrap())
            .await
            .unwrap_err();
        assert_eq!(sensitive_err.code, ErrorCode::SecurityViolation);

        // Authorizing via the Rust-side picker allows the canonical path.
        let canonical_outside = std::fs::canonicalize(&outside_pack).unwrap();
        state.authorize_picked_pack_file(canonical_outside.clone());
        assert_eq!(
            require_authorized_pack_file(&state, outside_pack.to_str().unwrap())
                .await
                .unwrap(),
            canonical_outside
        );

        // Files inside the app's managed learning-packs directory are allowed without picking.
        let managed_dir = state.data_dir().join("learning-packs");
        std::fs::create_dir_all(&managed_dir).unwrap();
        let managed_pack = managed_dir.join("exported.sourcework-learning");
        std::fs::write(&managed_pack, b"pack").unwrap();
        let canonical_managed = std::fs::canonicalize(&managed_pack).unwrap();
        assert_eq!(
            require_authorized_pack_file(&state, managed_pack.to_str().unwrap())
                .await
                .unwrap(),
            canonical_managed
        );
    }
}
