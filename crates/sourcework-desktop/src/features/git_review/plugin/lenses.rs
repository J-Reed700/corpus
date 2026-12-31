//! Review lens commands: per-review lens updates and saved reusable lenses.

use super::args;
use crate::interfaces::di::Container;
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
    container: State<'_, Container>,
) -> Result<GitReviewDto, ApiError> {
    let id = args::review_id(&review_id)?;
    let lens = ReviewLens::try_from(lens)?;
    Ok(container.git_review().lenses().set_lens(&id, lens).await?)
}

/// Lists all saved reusable review lenses in display order.
#[tauri::command]
#[specta::specta]
pub async fn git_review_lenses(
    container: State<'_, Container>,
) -> Result<Vec<SavedReviewLensDto>, ApiError> {
    Ok(container.git_review().lenses().list().await?)
}

/// Creates or updates a saved reusable review lens.
#[tauri::command]
#[specta::specta]
pub async fn git_review_save_lens(
    input: SaveReviewLensInputDto,
    container: State<'_, Container>,
) -> Result<SavedReviewLensDto, ApiError> {
    Ok(container.git_review().lenses().save(input).await?)
}

/// Deletes a saved reusable review lens by id.
#[tauri::command]
#[specta::specta]
pub async fn git_review_delete_lens(
    id: String,
    container: State<'_, Container>,
) -> Result<(), ApiError> {
    let id = args::lens_id(&id)?;
    Ok(container.git_review().lenses().delete(&id).await?)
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
    container: State<'_, Container>,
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
        Some(container.core.data_dir()),
    )
    .map_err(ApiError::from)?;
    validate_rubric_extension(&file_path)?;
    let path_str = file_path.to_string_lossy().into_owned();
    let content = container
        .git_review()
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
    container: State<'_, Container>,
) -> Result<String, ApiError> {
    let file_path = std::path::Path::new(&path);
    sourcework_core::shared::fs::confinement::reject_sensitive_path(
        file_path,
        Some(container.core.data_dir()),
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
    let authorized = container.git_review().is_picked_file(&canonical)
        || container.git_review().is_picked_folder(&canonical)
        || container
            .security_context()
            .file_access_config()
            .validate_path(&canonical)
            .is_ok();
    if !authorized {
        return Err(ApiError::from(AppError::PermissionDenied(
            "Choose a rubric file through the file picker first.".to_string(),
        )));
    }
    Ok(container
        .git_review()
        .lenses()
        .read_rubric_file(&canonical.to_string_lossy())
        .await?)
}
