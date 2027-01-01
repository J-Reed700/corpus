//! Opening a repository, listing refs and commits, and a review's life: make
//! it, read it, change what it compares, refresh it, rename it, finish it,
//! delete it.

use super::args;
use crate::interfaces::di::states::GitReviewState;
use sourcework_core::application::contracts::git_review::{
    CommitSummaryDto, ComparisonSpecDto, GitRepositoryDto, GitReviewDto, GitReviewSummaryDto,
    RefSummaryDto, RefreshOutcomeDto, ReviewLensDto, ReviewStateDto,
};
use sourcework_core::domain::git_review::{ComparisonSpec, DocumentSource, ReviewLens};
use sourcework_core::shared::error::AppError;
use sourcework_core::shared::fs::CanonicalRoot;
use sourcework_core::shared::ipc::ApiError;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Runtime, State};
use tauri_plugin_dialog::DialogExt;

async fn canonicalize_safe_file(raw: &str, data_dir: PathBuf) -> Result<PathBuf, ApiError> {
    let path = PathBuf::from(raw.trim());
    tokio::task::spawn_blocking(move || -> sourcework_core::shared::Result<PathBuf> {
        sourcework_core::shared::fs::confinement::reject_sensitive_path(&path, Some(&data_dir))?;
        let canonical = std::fs::canonicalize(&path).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                AppError::NotFound(format!("File not found: {}", path.display()))
            } else {
                AppError::InvalidInput(format!("Could not open {}: {error}", path.display()))
            }
        })?;
        sourcework_core::shared::fs::confinement::reject_sensitive_path(
            &canonical,
            Some(&data_dir),
        )?;
        Ok(canonical)
    })
    .await
    .map_err(|error| {
        ApiError::from(AppError::InternalError(format!(
            "Review file validation task failed: {error}"
        )))
    })?
    .map_err(ApiError::from)
}

async fn canonicalize_safe_folder(raw: &str, data_dir: PathBuf) -> Result<PathBuf, ApiError> {
    let path = PathBuf::from(raw.trim());
    tokio::task::spawn_blocking(move || -> sourcework_core::shared::Result<PathBuf> {
        sourcework_core::shared::fs::confinement::reject_sensitive_root(&path, Some(&data_dir))?;
        let canonical = std::fs::canonicalize(&path).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                AppError::NotFound(format!("Folder not found: {}", path.display()))
            } else {
                AppError::InvalidInput(format!("Could not open {}: {error}", path.display()))
            }
        })?;
        sourcework_core::shared::fs::confinement::reject_sensitive_root(
            &canonical,
            Some(&data_dir),
        )?;
        Ok(canonical)
    })
    .await
    .map_err(|error| {
        ApiError::from(AppError::InternalError(format!(
            "Review folder validation task failed: {error}"
        )))
    })?
    .map_err(ApiError::from)
}

async fn is_known_explorer_folder(
    state: &GitReviewState,
    canonical: &Path,
) -> Result<bool, ApiError> {
    let key = CanonicalRoot::from_canonical_path(canonical).into_string();
    state
        .is_known_explorer_folder(&key)
        .await
        .map_err(ApiError::from)
}

pub(super) async fn require_authorized_review_folder(
    state: &GitReviewState,
    raw: &str,
) -> Result<PathBuf, ApiError> {
    let canonical = match canonicalize_safe_folder(raw, state.data_dir.clone()).await {
        Ok(canonical) => canonical,
        Err(err) if err.code == sourcework_core::shared::ipc::ErrorCode::SecurityViolation => {
            return Err(err);
        }
        Err(_) => {
            return Err(ApiError::from(AppError::PermissionDenied(
                "Choose this folder through the folder picker before reviewing it.".to_string(),
            )));
        }
    };
    let key = CanonicalRoot::from_canonical_path(&canonical).into_string();
    let authorized = state.git_review.is_picked_folder(&canonical)
        || is_known_explorer_folder(state, &canonical).await?
        || state
            .git_review
            .has_review_for_root(&key)
            .await
            .map_err(ApiError::from)?
        || state.file_access_config.validate_path(&canonical).is_ok();
    if !authorized {
        return Err(ApiError::from(AppError::PermissionDenied(
            "Choose this folder through the folder picker before reviewing it.".to_string(),
        )));
    }
    Ok(canonical)
}

async fn require_authorized_review_file(
    state: &GitReviewState,
    raw: &str,
) -> Result<PathBuf, ApiError> {
    let canonical = match canonicalize_safe_file(raw, state.data_dir.clone()).await {
        Ok(canonical) => canonical,
        Err(err) if err.code == sourcework_core::shared::ipc::ErrorCode::SecurityViolation => {
            return Err(err);
        }
        Err(_) => {
            return Err(ApiError::from(AppError::PermissionDenied(
                "Choose this file through the file picker before reviewing it.".to_string(),
            )));
        }
    };
    let authorized = state.git_review.is_picked_file(&canonical)
        || state.git_review.is_picked_folder(&canonical)
        || state.file_access_config.validate_path(&canonical).is_ok();
    if !authorized {
        return Err(ApiError::from(AppError::PermissionDenied(
            "Choose this file through the file picker before reviewing it.".to_string(),
        )));
    }
    Ok(canonical)
}

async fn require_authorized_comparison(
    state: &GitReviewState,
    comparison: &ComparisonSpec,
) -> Result<(), ApiError> {
    match comparison {
        ComparisonSpec::Document {
            head: DocumentSource::File { path },
        } => {
            let _ = require_authorized_review_file(state, path).await?;
        }
        ComparisonSpec::DocumentComparison { base, head } => {
            if let DocumentSource::File { path } = base {
                let _ = require_authorized_review_file(state, path).await?;
            }
            if let DocumentSource::File { path } = head {
                let _ = require_authorized_review_file(state, path).await?;
            }
        }
        ComparisonSpec::FolderBaseline { root } => {
            let _ = require_authorized_review_folder(state, root).await?;
        }
        ComparisonSpec::FolderComparison {
            base_root,
            head_root,
        } => {
            let _ = require_authorized_review_folder(state, base_root).await?;
            let _ = require_authorized_review_folder(state, head_root).await?;
        }
        _ => {}
    }
    Ok(())
}

/// Opens the native OS file picker from Rust, validates the chosen file against
/// sensitive-path rules, authorizes it for Review in this session, and returns
/// its canonical path (`None` when cancelled).
#[tauri::command]
#[specta::specta]
pub async fn git_review_pick_file<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, GitReviewState>,
) -> Result<Option<String>, ApiError> {
    let picked = tokio::task::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Choose a file to review")
            .blocking_pick_file()
            .and_then(|picked| picked.into_path().ok())
    })
    .await
    .map_err(|error| {
        ApiError::from(AppError::InternalError(format!(
            "File picker task failed: {error}"
        )))
    })?;

    let Some(picked_path) = picked else {
        return Ok(None);
    };
    let canonical =
        canonicalize_safe_file(&picked_path.to_string_lossy(), state.data_dir.clone()).await?;
    state.git_review.authorize_picked_file(canonical.clone());
    Ok(Some(canonical.to_string_lossy().into_owned()))
}

/// Opens the native OS folder picker from Rust, validates the chosen folder
/// against sensitive-root rules, authorizes it for Review in this session, and
/// returns its canonical path (`None` when cancelled).
#[tauri::command]
#[specta::specta]
pub async fn git_review_pick_folder<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, GitReviewState>,
) -> Result<Option<String>, ApiError> {
    let picked = tokio::task::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Choose a folder to review")
            .blocking_pick_folder()
            .and_then(|picked| picked.into_path().ok())
    })
    .await
    .map_err(|error| {
        ApiError::from(AppError::InternalError(format!(
            "Folder picker task failed: {error}"
        )))
    })?;

    let Some(picked_path) = picked else {
        return Ok(None);
    };
    let canonical =
        canonicalize_safe_folder(&picked_path.to_string_lossy(), state.data_dir.clone()).await?;
    state.git_review.authorize_picked_folder(canonical.clone());
    Ok(Some(canonical.to_string_lossy().into_owned()))
}

/// Opens the repository containing `path`, and keeps it open for the commands
/// that follow.
#[tauri::command]
#[specta::specta]
pub async fn git_review_open_repository(
    path: String,
    state: State<'_, GitReviewState>,
) -> Result<GitRepositoryDto, ApiError> {
    open_authorized_repository(state.inner(), &path).await
}

async fn open_authorized_repository(
    state: &GitReviewState,
    path: &str,
) -> Result<GitRepositoryDto, ApiError> {
    let canonical = require_authorized_review_folder(state, path).await?;
    let repository = state
        .git_review
        .open_repository(&canonical.to_string_lossy())
        .await?;
    // A folder inside a repository opens the whole of it, and the page asks for
    // the top folder from then on: choosing the one is choosing the other.
    // Unless the top is a folder Sourcework never opens.
    if let Ok(root) = canonicalize_safe_folder(&repository.root, state.data_dir.clone()).await {
        state.git_review.authorize_picked_folder(root);
    }
    Ok(repository)
}

/// Branches, remote branches and tags matching `query`, each counted against
/// the repository's default branch.
#[tauri::command]
#[specta::specta]
pub async fn git_review_list_refs(
    root: String,
    query: Option<String>,
    limit: Option<u32>,
    state: State<'_, GitReviewState>,
) -> Result<Vec<RefSummaryDto>, ApiError> {
    list_authorized_refs(state.inner(), &root, query, limit).await
}

async fn list_authorized_refs(
    state: &GitReviewState,
    root: &str,
    query: Option<String>,
    limit: Option<u32>,
) -> Result<Vec<RefSummaryDto>, ApiError> {
    let canonical = require_authorized_review_folder(state, root).await?;
    Ok(state
        .git_review
        .list_refs(&canonical.to_string_lossy(), query, limit)
        .await?)
}

/// Commits reachable from `head` and not from `exclude`, newest first; only
/// those touching `path` when given.
#[tauri::command]
#[specta::specta]
pub async fn git_review_list_commits(
    root: String,
    head: String,
    exclude: Option<String>,
    path: Option<String>,
    limit: Option<u32>,
    state: State<'_, GitReviewState>,
) -> Result<Vec<CommitSummaryDto>, ApiError> {
    list_authorized_commits(state.inner(), &root, &head, exclude, path, limit).await
}

async fn list_authorized_commits(
    state: &GitReviewState,
    root: &str,
    head: &str,
    exclude: Option<String>,
    path: Option<String>,
    limit: Option<u32>,
) -> Result<Vec<CommitSummaryDto>, ApiError> {
    let canonical = require_authorized_review_folder(state, root).await?;
    let head = args::rev_spec(head)?;
    let exclude = args::optional_rev(exclude)?;
    let path = args::optional_path(path)?;
    Ok(state
        .git_review
        .list_commits(&canonical.to_string_lossy(), head, exclude, path, limit)
        .await?)
}

/// Makes a review of `comparison` (Git repository, document, document
/// comparison, or Git-less folder), with its first round and optional review
/// lens. A title left out is made from the comparison.
#[tauri::command]
#[specta::specta]
pub async fn git_review_create(
    root: Option<String>,
    comparison: ComparisonSpecDto,
    title: Option<String>,
    lens: Option<ReviewLensDto>,
    state: State<'_, GitReviewState>,
) -> Result<GitReviewDto, ApiError> {
    let comparison = ComparisonSpec::try_from(comparison)?;
    let lens = lens.map(ReviewLens::try_from).transpose()?;
    if let Some(root_path) = root.as_deref() {
        let _ = require_authorized_review_folder(state.inner(), root_path).await?;
    }
    require_authorized_comparison(state.inner(), &comparison).await?;
    Ok(state
        .git_review
        .snapshots()
        .create(root.as_deref(), comparison, title, lens)
        .await?)
}

/// Reviews, most recently touched first; those of one repository when `root`
/// is given.
#[tauri::command]
#[specta::specta]
pub async fn git_review_list(
    root: Option<String>,
    state: State<'_, GitReviewState>,
) -> Result<Vec<GitReviewSummaryDto>, ApiError> {
    Ok(state.git_review.list(root.as_deref()).await?)
}

/// The review with its latest round, and whether the repository has moved on
/// from it.
#[tauri::command]
#[specta::specta]
pub async fn git_review_get(
    review_id: String,
    state: State<'_, GitReviewState>,
) -> Result<GitReviewDto, ApiError> {
    let id = args::review_id(&review_id)?;
    Ok(state.git_review.get(&id).await?)
}

/// Changes what the review compares and makes a round of it.
#[tauri::command]
#[specta::specta]
pub async fn git_review_set_comparison(
    review_id: String,
    comparison: ComparisonSpecDto,
    state: State<'_, GitReviewState>,
) -> Result<RefreshOutcomeDto, ApiError> {
    let id = args::review_id(&review_id)?;
    let comparison = ComparisonSpec::try_from(comparison)?;
    require_authorized_comparison(state.inner(), &comparison).await?;
    Ok(state
        .git_review
        .snapshots()
        .set_comparison(&id, comparison)
        .await?)
}

/// Makes the next round when what the review shows has changed, moving every
/// discussion with it.
#[tauri::command]
#[specta::specta]
pub async fn git_review_refresh(
    review_id: String,
    state: State<'_, GitReviewState>,
) -> Result<RefreshOutcomeDto, ApiError> {
    let id = args::review_id(&review_id)?;
    Ok(state.git_review.snapshots().refresh(&id).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn git_review_rename(
    review_id: String,
    title: String,
    state: State<'_, GitReviewState>,
) -> Result<(), ApiError> {
    let id = args::review_id(&review_id)?;
    Ok(state.git_review.rename(&id, &title).await?)
}

/// Marks the review done, or open again.
#[tauri::command]
#[specta::specta]
pub async fn git_review_set_state(
    review_id: String,
    state: ReviewStateDto,
    review_state: State<'_, GitReviewState>,
) -> Result<(), ApiError> {
    let id = args::review_id(&review_id)?;
    Ok(review_state
        .git_review
        .set_state(&id, args::review_state(state))
        .await?)
}

/// Deletes the review with its rounds, discussions and marks. Its
/// conversations are deleted too when asked; otherwise they stay as threads
/// of the folder.
#[tauri::command]
#[specta::specta]
pub async fn git_review_delete(
    review_id: String,
    with_conversations: bool,
    state: State<'_, GitReviewState>,
) -> Result<(), ApiError> {
    let id = args::review_id(&review_id)?;
    Ok(state
        .git_review
        .delete(state.review_threads(), &id, with_conversations)
        .await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::common::setup_test_container;
    use sourcework_core::shared::ipc::ErrorCode;

    #[tokio::test]
    async fn review_authorization_rejects_unpicked_and_sensitive_paths_and_allows_picked() {
        let container = setup_test_container().await.expect("test container");
        let state = GitReviewState::from_container(&container);
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("draft.md");
        std::fs::write(&file, "# Draft").unwrap();

        // Unpicked file and folder must be refused with PermissionDenied.
        let file_err = require_authorized_review_file(&state, file.to_str().unwrap())
            .await
            .unwrap_err();
        assert_eq!(file_err.code, ErrorCode::PermissionDenied);

        let folder_err = require_authorized_review_folder(&state, folder.path().to_str().unwrap())
            .await
            .unwrap_err();
        assert_eq!(folder_err.code, ErrorCode::PermissionDenied);

        // App data dir must be refused with SecurityViolation.
        let app_err = require_authorized_review_folder(&state, state.data_dir.to_str().unwrap())
            .await
            .unwrap_err();
        assert_eq!(app_err.code, ErrorCode::SecurityViolation);

        // Once authorized via Rust-side native picker helpers, both succeed.
        let canonical_file = std::fs::canonicalize(&file).unwrap();
        state
            .git_review
            .authorize_picked_file(canonical_file.clone());
        assert_eq!(
            require_authorized_review_file(&state, file.to_str().unwrap())
                .await
                .unwrap(),
            canonical_file
        );

        let canonical_folder = std::fs::canonicalize(folder.path()).unwrap();
        state
            .git_review
            .authorize_picked_folder(canonical_folder.clone());
        assert_eq!(
            require_authorized_review_folder(&state, folder.path().to_str().unwrap())
                .await
                .unwrap(),
            canonical_folder
        );
    }

    #[tokio::test]
    async fn opening_a_folder_inside_a_repository_authorizes_the_whole_of_it() {
        let container = setup_test_container().await.expect("test container");
        let state = GitReviewState::from_container(&container);
        let repository = tempfile::tempdir().unwrap();
        let status = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(repository.path())
            .status()
            .unwrap();
        assert!(status.success());
        let inside = repository.path().join("src");
        std::fs::create_dir(&inside).unwrap();
        let inside = std::fs::canonicalize(&inside).unwrap();
        state.git_review.authorize_picked_folder(inside.clone());

        let opened = open_authorized_repository(&state, inside.to_str().unwrap())
            .await
            .unwrap();

        // What the page asks with from now on.
        assert_eq!(
            require_authorized_review_folder(&state, &opened.root)
                .await
                .unwrap(),
            std::fs::canonicalize(repository.path()).unwrap()
        );
    }

    #[tokio::test]
    async fn list_refs_and_list_commits_reject_unpicked_repositories() {
        let container = setup_test_container().await.expect("test container");
        let state = GitReviewState::from_container(&container);
        let repository = tempfile::tempdir().unwrap();
        let status = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(repository.path())
            .status()
            .unwrap();
        assert!(status.success());

        let refs_err =
            list_authorized_refs(&state, repository.path().to_str().unwrap(), None, None)
                .await
                .unwrap_err();
        assert_eq!(refs_err.code, ErrorCode::PermissionDenied);

        let commits_err = list_authorized_commits(
            &state,
            repository.path().to_str().unwrap(),
            "HEAD",
            None,
            None,
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(commits_err.code, ErrorCode::PermissionDenied);
    }
}
