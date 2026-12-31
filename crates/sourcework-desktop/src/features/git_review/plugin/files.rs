//! A round's files and diffs, files at other commits, and "viewed" marks.

use super::args;
use crate::interfaces::di::states::GitReviewState;
use sourcework_core::application::contracts::git_review::{
    DiffOptionsDto, FileChangeListDto, FileDiffDto, FileSideDto, FilterDto,
};
use sourcework_core::domain::git_review::filter::Filter;
use sourcework_core::domain::git_review::DiffOptions;
use sourcework_core::shared::ipc::ApiError;
use tauri::State;

/// The round's files through `filter`, with what it hid and why.
#[tauri::command]
#[specta::specta]
pub async fn git_review_files(
    review_id: String,
    snapshot_id: String,
    filter: FilterDto,
    state: State<'_, GitReviewState>,
) -> Result<FileChangeListDto, ApiError> {
    let review = args::review_id(&review_id)?;
    let snapshot = args::snapshot_id(&snapshot_id)?;
    let filter = Filter::try_from(filter)?;
    Ok(state
        .git_review
        .diffs()
        .files(&review, &snapshot, &filter)
        .await?)
}

/// A file's two versions and the diff between them. `extended` reads past the
/// usual size limit, for a file the page called too large and the person
/// chose to load anyway.
#[tauri::command]
#[specta::specta]
pub async fn git_review_file_diff(
    review_id: String,
    snapshot_id: String,
    path: String,
    options: DiffOptionsDto,
    extended: bool,
    state: State<'_, GitReviewState>,
) -> Result<FileDiffDto, ApiError> {
    let review = args::review_id(&review_id)?;
    let snapshot = args::snapshot_id(&snapshot_id)?;
    let path = args::repo_path(&path)?;
    Ok(state
        .git_review
        .diffs()
        .file_diff(
            &review,
            &snapshot,
            &path,
            DiffOptions::from(options),
            extended,
        )
        .await?)
}

/// A file as it was at `commit`, which is any revision the repository can
/// resolve: for a reference to a commit other than the review's own.
#[tauri::command]
#[specta::specta]
pub async fn git_review_file_at(
    review_id: String,
    path: String,
    commit: String,
    state: State<'_, GitReviewState>,
) -> Result<FileSideDto, ApiError> {
    let review = args::review_id(&review_id)?;
    let path = args::repo_path(&path)?;
    let commit = args::rev_spec(&commit)?;
    Ok(state
        .git_review
        .diffs()
        .file_at(&review, path, commit)
        .await?)
}

/// Marks the file viewed at the version the latest round shows, or clears the
/// mark.
#[tauri::command]
#[specta::specta]
pub async fn git_review_set_viewed(
    review_id: String,
    path: String,
    viewed: bool,
    state: State<'_, GitReviewState>,
) -> Result<(), ApiError> {
    let review = args::review_id(&review_id)?;
    let path = args::repo_path(&path)?;
    Ok(state
        .git_review
        .diffs()
        .set_viewed(&review, &path, viewed)
        .await?)
}
