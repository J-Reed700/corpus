//! Saved filters, and what Review keeps per repository.

use super::args;
use super::reviews::require_authorized_review_folder;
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
    Ok(state.git_review.filters().presets(root.as_deref()).await?)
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
    authorized_repository_settings(state.inner(), &root).await
}

async fn authorized_repository_settings(
    state: &GitReviewState,
    root: &str,
) -> Result<RepositorySettingsDto, ApiError> {
    let canonical = require_authorized_review_folder(state, root).await?;
    Ok(state
        .git_review
        .filters()
        .repository_settings(&canonical.to_string_lossy())
        .await?)
}

#[tauri::command]
#[specta::specta]
pub async fn git_review_set_repository_settings(
    settings: RepositorySettingsDto,
    state: State<'_, GitReviewState>,
) -> Result<RepositorySettingsDto, ApiError> {
    set_authorized_repository_settings(state.inner(), settings).await
}

async fn set_authorized_repository_settings(
    state: &GitReviewState,
    mut settings: RepositorySettingsDto,
) -> Result<RepositorySettingsDto, ApiError> {
    let canonical = require_authorized_review_folder(state, &settings.root).await?;
    settings.root = canonical.to_string_lossy().into_owned();
    Ok(state
        .git_review
        .filters()
        .set_repository_settings(settings)
        .await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::common::setup_test_container;
    use sourcework_core::shared::ipc::ErrorCode;

    #[tokio::test]
    async fn repository_settings_commands_reject_unpicked_roots_and_allow_picked() {
        let container = setup_test_container().await.expect("test container");
        let state = GitReviewState::from_container(&container);
        let repository = tempfile::tempdir().unwrap();
        let status = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(repository.path())
            .status()
            .unwrap();
        assert!(status.success());
        let root = repository.path().to_str().unwrap().to_owned();

        let get_err = authorized_repository_settings(&state, &root)
            .await
            .unwrap_err();
        assert_eq!(get_err.code, ErrorCode::PermissionDenied);

        let dto = RepositorySettingsDto {
            root: root.clone(),
            default_base: None,
            generated_globs: vec!["*.lock".to_owned()],
            last_preset_id: None,
        };
        let set_err = set_authorized_repository_settings(&state, dto.clone())
            .await
            .unwrap_err();
        assert_eq!(set_err.code, ErrorCode::PermissionDenied);

        let canonical = std::fs::canonicalize(repository.path()).unwrap();
        state.git_review.authorize_picked_folder(canonical.clone());

        let saved = set_authorized_repository_settings(&state, dto)
            .await
            .unwrap();
        assert_eq!(saved.root, canonical.to_string_lossy());
        assert_eq!(saved.generated_globs, vec!["*.lock".to_owned()]);

        let loaded = authorized_repository_settings(&state, &root).await.unwrap();
        assert_eq!(loaded, saved);
    }
}
