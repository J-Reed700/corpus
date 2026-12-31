//! Saved filters, and what Review keeps per repository.

use super::args;
use crate::interfaces::di::states::GitReviewState;
use sourcework_core::application::contracts::git_review::{
    FilterDto, PresetDto, RepositorySettingsDto,
};
use sourcework_core::domain::git_review::filter::Filter;
use sourcework_core::shared::ipc::ApiError;
use tauri::State;

/// The presets a repository's filter bar lists: its own and the shared ones.
/// With no `root`, the shared ones alone.
#[tauri::command]
#[specta::specta]
pub async fn git_review_presets(
    root: Option<String>,
    state: State<'_, GitReviewState>,
) -> Result<Vec<PresetDto>, ApiError> {
    Ok(state
        .git_review
        .filters()
        .presets(root.as_deref())
        .await?)
}

/// Saves a filter under a name: a new preset at the end of the list, or, with
/// an `id`, a change to that preset that keeps its place. A `root` of none
/// shares it with every repository.
#[tauri::command]
#[specta::specta]
pub async fn git_review_save_preset(
    id: Option<String>,
    root: Option<String>,
    name: String,
    filter: FilterDto,
    state: State<'_, GitReviewState>,
) -> Result<PresetDto, ApiError> {
    let id = id.as_deref().map(args::preset_id).transpose()?;
    let filter = Filter::try_from(filter)?;
    Ok(state
        .git_review
        .filters()
        .save_preset(id, root, &name, &filter)
        .await?)
}

#[tauri::command]
#[specta::specta]
pub async fn git_review_delete_preset(
    id: String,
    state: State<'_, GitReviewState>,
) -> Result<(), ApiError> {
    let id = args::preset_id(&id)?;
    Ok(state.git_review.filters().delete_preset(&id).await?)
}

/// Puts the repository's presets in the order given, which must name each of
/// them once.
#[tauri::command]
#[specta::specta]
pub async fn git_review_reorder_presets(
    root: Option<String>,
    ids: Vec<String>,
    state: State<'_, GitReviewState>,
) -> Result<(), ApiError> {
    let order = ids
        .iter()
        .map(|id| args::preset_id(id))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(state
        .git_review
        .filters()
        .reorder_presets(root.as_deref(), &order)
        .await?)
}

#[tauri::command]
#[specta::specta]
pub async fn git_review_repository_settings(
    root: String,
    state: State<'_, GitReviewState>,
) -> Result<RepositorySettingsDto, ApiError> {
    Ok(state
        .git_review
        .filters()
        .repository_settings(&root)
        .await?)
}

#[tauri::command]
#[specta::specta]
pub async fn git_review_set_repository_settings(
    settings: RepositorySettingsDto,
    state: State<'_, GitReviewState>,
) -> Result<RepositorySettingsDto, ApiError> {
    Ok(state
        .git_review
        .filters()
        .set_repository_settings(settings)
        .await?)
}
