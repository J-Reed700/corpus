//! Review lens commands: per-review lens updates and saved reusable lenses.

use super::args;
use crate::interfaces::di::states::GitReviewState;
use sourcework_core::application::contracts::git_review::{
    GitReviewDto, ReviewLensDto, SaveReviewLensInputDto, SavedReviewLensDto,
};
use sourcework_core::domain::git_review::ReviewLens;
use sourcework_core::shared::error::AppError;
use sourcework_core::shared::ipc::ApiError;
use tauri::{AppHandle, Runtime, State};
use tauri_plugin_dialog::DialogExt;

/// Updates the review lens attached to `review_id` and returns the refreshed
/// review summary.
#[tauri::command]
#[specta::specta]
pub async fn git_review_set_lens(
    review_id: String,
    lens: ReviewLensDto,
    state: State<'_, GitReviewState>,
) -> Result<GitReviewDto, ApiError> {
    let id = args::review_id(&review_id)?;
    let lens = ReviewLens::try_from(lens)?;
    Ok(state.git_review.lenses().set_lens(&id, lens).await?)
}

/// Lists all saved reusable review lenses in display order.
#[tauri::command]
#[specta::specta]
pub async fn git_review_lenses(
    state: State<'_, GitReviewState>,
) -> Result<Vec<SavedReviewLensDto>, ApiError> {
    Ok(state.git_review.lenses().list().await?)
}

/// Creates or updates a saved reusable review lens.
#[tauri::command]
#[specta::specta]
pub async fn git_review_save_lens(
    input: SaveReviewLensInputDto,
    state: State<'_, GitReviewState>,
) -> Result<SavedReviewLensDto, ApiError> {
    Ok(state.git_review.lenses().save(input).await?)
}

/// Deletes a saved reusable review lens by id.
#[tauri::command]
#[specta::specta]
pub async fn git_review_delete_lens(
    id: String,
    state: State<'_, GitReviewState>,
) -> Result<(), ApiError> {
    let id = args::lens_id(&id)?;
    Ok(state.git_review.lenses().delete(&id).await?)
}

const RUBRIC_EXTENSIONS: [&str; 5] = ["md", "markdown", "txt", "docx", "pdf"];

fn validate_rubric_extension(path: &std::path::Path) -> Result<(), ApiError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    if !matches!(
        ext.as_deref(),
        Some("md" | "markdown" | "txt" | "docx" | "pdf")
    ) {
        return Err(ApiError::from(AppError::InvalidInput(
            "Rubric files must be .md, .txt, .docx, or .pdf.".to_string(),
        )));
    }
    Ok(())
}

/// Opens the native OS file picker in Rust to choose a rubric file
/// (`.md`, `.txt`, `.docx`, `.pdf`) and returns its extracted text, or `None`
/// when cancelled. The webview never supplies an arbitrary host path.
#[tauri::command]
#[specta::specta]
pub async fn git_review_pick_rubric_file<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, GitReviewState>,
) -> Result<Option<String>, ApiError> {
    let picked = tokio::task::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Choose a rubric file")
            .add_filter("Rubric files", &RUBRIC_EXTENSIONS)
            .blocking_pick_file()
            .and_then(|picked| picked.into_path().ok())
    })
    .await
    .map_err(|error| {
        ApiError::from(AppError::InternalError(format!(
            "Rubric file picker task failed: {error}"
        )))
    })?;

    let Some(file_path) = picked else {
        return Ok(None);
    };
    sourcework_core::shared::fs::confinement::reject_sensitive_path(
        &file_path,
        Some(state.data_dir.as_path()),
    )
    .map_err(ApiError::from)?;
    validate_rubric_extension(&file_path)?;
    let path_str = file_path.to_string_lossy().into_owned();
    let content = state
        .git_review
        .lenses()
        .read_rubric_file(&path_str)
        .await?;
    Ok(Some(content))
}

/// Loads a rubric file from disk (`.md`, `.txt`, `.docx`, `.pdf`) bounded by
/// `MAX_LENS_RUBRIC_BYTES`. Only reads paths explicitly authorized via a
/// Rust-side native picker or within `FileAccessConfig`'s allowed roots.
#[tauri::command]
#[specta::specta]
pub async fn git_review_read_rubric_file(
    path: String,
    state: State<'_, GitReviewState>,
) -> Result<String, ApiError> {
    let file_path = std::path::Path::new(&path);
    sourcework_core::shared::fs::confinement::reject_sensitive_path(
        file_path,
        Some(state.data_dir.as_path()),
    )
    .map_err(ApiError::from)?;
    validate_rubric_extension(file_path)?;
    let path_owned = file_path.to_path_buf();
    let canonical = tokio::task::spawn_blocking(move || std::fs::canonicalize(&path_owned))
        .await
        .map_err(|error| {
            ApiError::from(AppError::InternalError(format!(
                "Rubric path resolution failed: {error}"
            )))
        })?
        .map_err(|_| {
            ApiError::from(AppError::PermissionDenied(
                "Choose a rubric file through the file picker first.".to_string(),
            ))
        })?;
    let authorized = state.git_review.is_picked_file(&canonical)
        || state.git_review.is_picked_folder(&canonical)
        || state
            .file_access_config
            .validate_path(&canonical)
            .is_ok();
    if !authorized {
        return Err(ApiError::from(AppError::PermissionDenied(
            "Choose a rubric file through the file picker first.".to_string(),
        )));
    }
    Ok(state
        .git_review
        .lenses()
        .read_rubric_file(&canonical.to_string_lossy())
        .await?)
}
