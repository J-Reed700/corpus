//! Code hosts, and reviews of pull and merge requests: reading
//! (design §11.10). Each command is a thin edge over the service: what the
//! page sent is turned into domain values, or refused in the domain's words.
//! A host's token comes in through `git_review_save_forge_host` and goes
//! nowhere but the keychain.

use super::args;
use super::reviews::require_authorized_review_folder;
use crate::interfaces::di::states::GitReviewState;
use sourcework_core::application::contracts::git_review::{
    ChangeRequestDto, ChangeRequestQueryDto, ChangeRequestRefDto, ChangeRequestSummaryDto,
    ForgeHostDto, ForgeKindDto, ForgeProjectDto, ForgeUserDto, GitReviewDto, SyncOutcomeDto,
    TimelineDto,
};
use sourcework_core::domain::git_review::{ChangeRequestRef, ForgeKind};
use sourcework_core::shared::ipc::ApiError;
use sourcework_core::shared::AppError;
use sourcework_review::forge::OpenTarget;
use tauri::State;

/// The code hosts: those the person added, and github.com and gitlab.com
/// when they haven't, ready to connect.
#[tauri::command]
#[specta::specta]
pub async fn git_review_forge_hosts(
    state: State<'_, GitReviewState>,
) -> Result<Vec<ForgeHostDto>, ApiError> {
    Ok(state.git_review.forge().hosts().await?)
}

/// Saves a host and, when one is given, its token, which goes to the
/// keychain and is never sent back. `api_base` left out is the default
/// address of the host's kind; `read_only` left out keeps what the host had.
#[tauri::command]
#[specta::specta]
pub async fn git_review_save_forge_host(
    host: String,
    kind: ForgeKindDto,
    api_base: Option<String>,
    aliases: Vec<String>,
    token: Option<String>,
    read_only: Option<bool>,
    state: State<'_, GitReviewState>,
) -> Result<ForgeHostDto, ApiError> {
    Ok(state
        .git_review
        .forge()
        .save_host(
            &host,
            ForgeKind::from(kind),
            api_base,
            aliases,
            token,
            read_only,
        )
        .await?)
}

/// Removes a host and deletes its token. Returns how many linked reviews keep
/// it listed, 0 when it is gone.
#[tauri::command]
#[specta::specta]
pub async fn git_review_remove_forge_host(
    host: String,
    state: State<'_, GitReviewState>,
) -> Result<u32, ApiError> {
    Ok(state.git_review.forge().remove_host(&host).await?)
}

/// Asks the host who its token belongs to.
#[tauri::command]
#[specta::specta]
pub async fn git_review_test_forge_host(
    host: String,
    state: State<'_, GitReviewState>,
) -> Result<ForgeUserDto, ApiError> {
    Ok(state.git_review.forge().test_host(&host).await?)
}

/// The projects the repository at `root`'s remotes name on hosts the person
/// added.
#[tauri::command]
#[specta::specta]
pub async fn git_review_forge_projects(
    root: String,
    state: State<'_, GitReviewState>,
) -> Result<Vec<ForgeProjectDto>, ApiError> {
    forge_projects_for_authorized_root(state.inner(), &root).await
}

async fn forge_projects_for_authorized_root(
    state: &GitReviewState,
    root: &str,
) -> Result<Vec<ForgeProjectDto>, ApiError> {
    let canonical = require_authorized_review_folder(state, root).await?;
    Ok(state
        .git_review
        .forge()
        .projects(&canonical.to_string_lossy())
        .await?)
}

/// A project's change requests that satisfy `query`.
#[tauri::command]
#[specta::specta]
pub async fn git_review_list_change_requests(
    project: ForgeProjectDto,
    query: ChangeRequestQueryDto,
    state: State<'_, GitReviewState>,
) -> Result<Vec<ChangeRequestSummaryDto>, ApiError> {
    Ok(state
        .git_review
        .forge()
        .list_change_requests(&project, query)
        .await?)
}

/// Opens a pull or merge request as a review, by its web address (`url`) or
/// by which one it is (`change_request`). A request that already has a review
/// opens that one. `root` is the folder it is opened from: it becomes the
/// review's folder when it is a clone of the request's project.
#[tauri::command]
#[specta::specta]
pub async fn git_review_open_change_request(
    url: Option<String>,
    change_request: Option<ChangeRequestRefDto>,
    root: Option<String>,
    state: State<'_, GitReviewState>,
) -> Result<GitReviewDto, ApiError> {
    open_authorized_change_request(state.inner(), url, change_request, root).await
}

async fn open_authorized_change_request(
    state: &GitReviewState,
    url: Option<String>,
    change_request: Option<ChangeRequestRefDto>,
    root: Option<String>,
) -> Result<GitReviewDto, ApiError> {
    let target = match (url, change_request) {
        (_, Some(request)) => OpenTarget::Ref(ChangeRequestRef::try_from(&request)?),
        (Some(url), None) if !url.trim().is_empty() => OpenTarget::Url(url),
        _ => {
            return Err(AppError::InvalidInput(
                "Give the address of a pull or merge request, or which one it is.".to_owned(),
            )
            .into())
        }
    };
    let root = match root.filter(|root| !root.trim().is_empty()) {
        Some(raw) => Some(
            require_authorized_review_folder(state, &raw)
                .await?
                .to_string_lossy()
                .into_owned(),
        ),
        None => None,
    };
    Ok(state
        .git_review
        .forge()
        .open_change_request(target, root.as_deref())
        .await?)
}

/// The change request a review is of, as the last sync read it.
#[tauri::command]
#[specta::specta]
pub async fn git_review_change_request(
    review_id: String,
    state: State<'_, GitReviewState>,
) -> Result<ChangeRequestDto, ApiError> {
    let id = args::review_id(&review_id)?;
    Ok(state.git_review.forge().change_request(&id).await?)
}

/// The change request's conversation, oldest first.
#[tauri::command]
#[specta::specta]
pub async fn git_review_timeline(
    review_id: String,
    state: State<'_, GitReviewState>,
) -> Result<TimelineDto, ApiError> {
    let id = args::review_id(&review_id)?;
    Ok(state.git_review.forge().timeline(&id).await?)
}

/// Asks the host what is new and writes it down: threads, replies, the
/// request itself. Makes no round.
#[tauri::command]
#[specta::specta]
pub async fn git_review_sync_forge(
    review_id: String,
    state: State<'_, GitReviewState>,
) -> Result<SyncOutcomeDto, ApiError> {
    let id = args::review_id(&review_id)?;
    Ok(state.git_review.forge().sync(&id).await?)
}

/// A picture a description points at, fetched by the backend, as a data URL.
#[tauri::command]
#[specta::specta]
pub async fn git_review_load_remote_image(
    review_id: String,
    url: String,
    state: State<'_, GitReviewState>,
) -> Result<String, ApiError> {
    let id = args::review_id(&review_id)?;
    Ok(state
        .git_review
        .forge()
        .load_remote_image(&id, &url)
        .await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::common::setup_test_container;
    use sourcework_core::shared::ipc::ErrorCode;

    #[tokio::test]
    async fn forge_projects_and_open_change_request_reject_unpicked_roots() {
        let container = setup_test_container().await.expect("test container");
        let state = GitReviewState::from_container(&container);
        let repository = tempfile::tempdir().unwrap();
        let status = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(repository.path())
            .status()
            .unwrap();
        assert!(status.success());
        let root = repository.path().to_str().unwrap();

        let projects_err = forge_projects_for_authorized_root(&state, root)
            .await
            .unwrap_err();
        assert_eq!(projects_err.code, ErrorCode::PermissionDenied);

        let open_err = open_authorized_change_request(
            &state,
            Some("https://github.com/acme/widgets/pull/1".to_owned()),
            None,
            Some(root.to_owned()),
        )
        .await
        .unwrap_err();
        assert_eq!(open_err.code, ErrorCode::PermissionDenied);
    }
}
