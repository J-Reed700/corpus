//! `create_archive` / `restore_archive`: the two archive operations split
//! from their Tauri wrappers the same way `create.rs` and `restore.rs` are.
//!
//! Everything else in the archive command surface is configuration, which
//! goes straight to `ArchiveService` from `plugin.rs`.

use std::future::Future;
use std::path::PathBuf;

use crate::features::backup::archive::format::ArchiveError;
use crate::features::backup::archive::restore::RestoreOutcome;
use crate::features::backup::archive::service::ArchiveService;
use crate::features::backup::dto::{archive_outcome, ArchiveRunDto, RestoreArchiveResultDto};
use crate::interfaces::di::states::BackupState;
use sourcework_core::shared::error::AppError;
use sourcework_core::shared::ipc::{ApiError, ErrorCode};

/// Write one archive now.
pub async fn create_archive_impl(state: &BackupState) -> Result<ArchiveRunDto, AppError> {
    let result = state
        .archive_service
        .create_now()
        .await
        .map_err(AppError::from);

    result.map(|run| ArchiveRunDto {
        path: run.path.to_string_lossy().to_string(),
        created_at: run.created_at.to_rfc3339(),
        size: run.size,
        duration_ms: run.duration_ms,
    })
}

/// Restore from `source`, which the *user* picked through a native dialog in
/// `plugin.rs` — never a path the webview supplied.
///
/// Returns `ArchiveError` rather than `AppError` so the caller can still tell
/// a wrong passphrase from a corrupt file; `AppError` flattens both into a
/// string and the UI has to react differently to each.
pub async fn restore_archive_impl(
    source: PathBuf,
    secret: Option<String>,
    state: &BackupState,
) -> Result<RestoreArchiveResultDto, ArchiveError> {
    let result = state
        .archive_service
        .restore(&source, secret.as_deref())
        .await;

    result.map(restore_result_dto)
}

fn restore_result_dto(outcome: RestoreOutcome) -> RestoreArchiveResultDto {
    match outcome {
        RestoreOutcome::Restored {
            restart_required,
            reembed_required,
            vault_restored_to,
            files_restored,
            vault_error,
        } => RestoreArchiveResultDto {
            outcome: archive_outcome::RESTORED.to_string(),
            message: Some(
                if vault_error.is_some() {
                    "The database was restored, but the vault folder was not. Quit and reopen Sourcework."
                } else {
                    "Backup restored. Quit and reopen Sourcework; embeddings will rebuild in the background."
                }
                .to_string(),
            ),
            restart_required,
            reembed_required,
            vault_restored_to: vault_restored_to.map(|p| p.to_string_lossy().to_string()),
            files_restored,
            vault_error,
        },
        RestoreOutcome::NeedsSecret => RestoreArchiveResultDto {
            outcome: archive_outcome::NEEDS_SECRET.to_string(),
            message: Some(
                "This device does not have the backup key. Enter the passphrase or the 24-word recovery code."
                    .to_string(),
            ),
            restart_required: false,
            reembed_required: false,
            vault_restored_to: None,
            files_restored: 0,
            vault_error: None,
        },
        // The bare provider name; the UI writes the sentence around it.
        RestoreOutcome::NotHydrated(provider) => RestoreArchiveResultDto {
            outcome: archive_outcome::NOT_HYDRATED.to_string(),
            message: Some(provider),
            restart_required: false,
            reembed_required: false,
            vault_restored_to: None,
            files_restored: 0,
            vault_error: None,
        },
    }
}

/// Map a restore failure for IPC.
///
/// A wrong secret is the one error the user can act on directly, so it
/// crosses the wire as its own bare sentence rather than wrapped in
/// "Permission denied: …" — the dialog prints it verbatim under the field.
pub fn restore_api_error(err: ArchiveError) -> ApiError {
    match err {
        ArchiveError::WrongSecret => ApiError {
            code: ErrorCode::PermissionDenied,
            message: ArchiveError::WrongSecret.to_string(),
            details: None,
        },
        other => ApiError::from(AppError::from(other)),
    }
}

/// True once a restore attempt is over and the remembered source file should
/// be forgotten. A prompt for a secret, a file the cloud has not downloaded
/// yet, and a mistyped passphrase are all mid-conversation: the user answers
/// and calls again, and re-opening the file picker at them would be rude.
pub fn restore_attempt_is_finished(result: &Result<RestoreArchiveResultDto, ArchiveError>) -> bool {
    match result {
        Ok(dto) => dto.outcome == archive_outcome::RESTORED,
        Err(ArchiveError::WrongSecret) => false,
        Err(_) => true,
    }
}

/// Choose which archive path to restore from.
///
/// Reuses the previously picked file ONLY when `reuse_remembered_source` is
/// `true` (mid-conversation passphrase entry or cloud hydration retry). A
/// fresh restore (`reuse_remembered_source == false`) always invokes
/// `pick_source`, and cancelling the picker clears any stale remembered path
/// instead of falling back to it.
pub async fn resolve_restore_source<F, Fut>(
    service: &ArchiveService,
    reuse_remembered_source: bool,
    pick_source: F,
) -> Option<PathBuf>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Option<PathBuf>>,
{
    if reuse_remembered_source {
        if let Some(remembered) = service.remembered_restore_source().await {
            return Some(remembered);
        }
    }

    match pick_source().await {
        Some(picked) => {
            service.remember_restore_source(picked.clone()).await;
            Some(picked)
        }
        None => {
            service.forget_restore_source().await;
            None
        }
    }
}

/// What `plugin_restore_archive` returns when the user closes the file picker.
pub fn cancelled_restore() -> RestoreArchiveResultDto {
    RestoreArchiveResultDto {
        outcome: archive_outcome::CANCELLED.to_string(),
        message: None,
        restart_required: false,
        reembed_required: false,
        vault_restored_to: None,
        files_restored: 0,
        vault_error: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::common::setup_test_container;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn resolve_restore_source_ignores_stale_remembered_path_on_fresh_restore() {
        let container = setup_test_container().await.expect("test container");
        let state = BackupState::from_container(&container);
        let service = &state.archive_service;

        let first = PathBuf::from("/tmp/first.sourcework-backup");
        let second = PathBuf::from("/tmp/second.sourcework-backup");
        service.remember_restore_source(first).await;

        let picker_calls = AtomicUsize::new(0);
        let resolved = resolve_restore_source(service, false, || {
            picker_calls.fetch_add(1, Ordering::SeqCst);
            let second = second.clone();
            async move { Some(second) }
        })
        .await;

        assert_eq!(picker_calls.load(Ordering::SeqCst), 1);
        assert_eq!(resolved, Some(second.clone()));
        assert_eq!(service.remembered_restore_source().await, Some(second));
    }

    #[tokio::test]
    async fn resolve_restore_source_clears_remembered_path_when_fresh_picker_is_cancelled() {
        let container = setup_test_container().await.expect("test container");
        let state = BackupState::from_container(&container);
        let service = &state.archive_service;

        service
            .remember_restore_source(PathBuf::from("/tmp/stale.sourcework-backup"))
            .await;

        let resolved = resolve_restore_source(service, false, || async { None }).await;

        assert_eq!(resolved, None);
        assert_eq!(service.remembered_restore_source().await, None);
    }

    #[tokio::test]
    async fn resolve_restore_source_reuses_remembered_path_only_when_requested() {
        let container = setup_test_container().await.expect("test container");
        let state = BackupState::from_container(&container);
        let service = &state.archive_service;

        let remembered = PathBuf::from("/tmp/retry.sourcework-backup");
        service.remember_restore_source(remembered.clone()).await;

        let picker_calls = AtomicUsize::new(0);
        let resolved = resolve_restore_source(service, true, || {
            picker_calls.fetch_add(1, Ordering::SeqCst);
            async { Some(PathBuf::from("/tmp/should-not-be-picked.sourcework-backup")) }
        })
        .await;

        assert_eq!(picker_calls.load(Ordering::SeqCst), 0);
        assert_eq!(resolved, Some(remembered));
    }

    #[tokio::test]
    async fn resolve_restore_source_opens_picker_when_reuse_requested_without_remembered_path() {
        let container = setup_test_container().await.expect("test container");
        let state = BackupState::from_container(&container);
        let service = &state.archive_service;

        let picked = PathBuf::from("/tmp/picked.sourcework-backup");
        let resolved = resolve_restore_source(service, true, || {
            let picked = picked.clone();
            async move { Some(picked) }
        })
        .await;

        assert_eq!(resolved, Some(picked.clone()));
        assert_eq!(service.remembered_restore_source().await, Some(picked));
    }
}
