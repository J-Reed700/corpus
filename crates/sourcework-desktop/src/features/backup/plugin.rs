//! Backup Plugin - Backup and export operations
//!
//! Migrated from ipc/domains/backup.rs as part of Operation Scorched Earth Batch 4
//! `delete_backup` and `get_backup_info` are not implemented.

use crate::features::backup::commands as backup;
use crate::features::backup::dto::{
    ArchiveRunDto, ArchiveSetupDto, ArchiveStatusDto, BackupInfoDto, ConfirmArchiveSetupRequestDto,
    CreateBackupResultDto, ListBackupsResultDto, RestoreArchiveRequestDto, RestoreArchiveResultDto,
    RestoreBackupResultDto, SetArchiveKeepCountRequestDto, SetArchivePassphraseRequestDto,
};
use crate::interfaces::di::states::BackupState;
use sourcework_backup::archive::format;
use sourcework_core::shared::ipc::ApiError;
use tauri::{
    plugin::{Builder, TauriPlugin},
    AppHandle, Runtime, State,
};
use tauri_plugin_dialog::DialogExt;

// Request DTOs defined locally
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CreateBackupRequestDto {
    pub backup_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RestoreBackupRequestDto {
    pub backup_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ExportMarkdownRequestDto {
    /// `None` means the app's exports folder, which is the only place the
    /// backend will write. A supplied path is confined to that folder.
    #[serde(default)]
    pub output_dir: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ExportJsonRequestDto {
    /// `None` means the app's exports folder. See `ExportMarkdownRequestDto`.
    #[serde(default)]
    pub output_path: Option<String>,
    pub pretty: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ExportResultDto {
    pub count: usize,
    /// Where the files landed, so the UI can offer "Show in Finder" without
    /// guessing.
    pub output_dir: String,
}

#[tauri::command]
#[specta::specta]
pub async fn plugin_create_backup(
    request: CreateBackupRequestDto,
    state: State<'_, BackupState>,
) -> Result<CreateBackupResultDto, ApiError> {
    let backup_path = backup::create_backup_impl(request.backup_path, state.inner())
        .await
        .map_err(ApiError::from)?;

    // Report the real size and creation time. A failed metadata read keeps the
    // old fallbacks rather than failing the backup — the file exists either way.
    // repository-barrier-allow: reads the freshly written backup file's own metadata, not app state.
    let (size, created_at) = match tokio::fs::metadata(&backup_path).await {
        Ok(meta) => {
            let created = meta
                .modified()
                .ok()
                .map(|t| chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339())
                .unwrap_or_else(|| chrono::Utc::now().to_rfc3339());
            (meta.len(), created)
        }
        Err(e) => {
            tracing::warn!(error = %e, path = %backup_path, "backup written but metadata unreadable");
            (0, chrono::Utc::now().to_rfc3339())
        }
    };

    Ok(CreateBackupResultDto {
        backup_path,
        size,
        created_at,
    })
}

async fn attach_restart_required_if_closed(
    mut api_error: ApiError,
    state: &BackupState,
) -> ApiError {
    if !state.database.is_reachable().await {
        api_error.code = sourcework_core::shared::ipc::ErrorCode::RestartRequired;
    }
    api_error
}

#[tauri::command]
#[specta::specta]
pub async fn plugin_restore_backup(
    request: RestoreBackupRequestDto,
    state: State<'_, BackupState>,
) -> Result<RestoreBackupResultDto, ApiError> {
    if let Err(err) = backup::restore_backup_impl(request.backup_path, state.inner()).await {
        return Err(attach_restart_required_if_closed(ApiError::from(err), state.inner()).await);
    }

    Ok(RestoreBackupResultDto {
        success: true,
        restored_count: 0,
        message: Some("Backup restored successfully".to_string()),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn plugin_list_backups(
    state: State<'_, BackupState>,
) -> Result<ListBackupsResultDto, ApiError> {
    // Backups are written by BackupAdapter to <data_dir>/backups/*.db. The port
    // reads that directory and fills in created_at, file_count and version by
    // opening each backup.
    let data_dir = state.data_dir.clone();

    let backups = state
        .backup_port
        .list_backups(data_dir)
        .await
        .map_err(ApiError::from)?;

    Ok(ListBackupsResultDto {
        backups: backups
            .into_iter()
            .map(|b| BackupInfoDto {
                path: b.path,
                name: b.name,
                created_at: b.created_at,
                version: b.version,
                file_count: b.file_count,
                size: b.size,
            })
            .collect(),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn plugin_export_markdown(
    request: ExportMarkdownRequestDto,
    state: State<'_, BackupState>,
) -> Result<ExportResultDto, ApiError> {
    let summary = backup::export_markdown_impl(request.output_dir, state.inner())
        .await
        .map_err(ApiError::from)?;

    Ok(ExportResultDto {
        count: summary.count(),
        output_dir: summary.output_dir,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn plugin_export_json(
    request: ExportJsonRequestDto,
    state: State<'_, BackupState>,
) -> Result<ExportResultDto, ApiError> {
    let summary = backup::export_json_impl(request.output_path, request.pretty, state.inner())
        .await
        .map_err(ApiError::from)?;

    Ok(ExportResultDto {
        count: summary.count(),
        output_dir: summary.output_dir,
    })
}

// ---------------------------------------------------------------------------
// Encrypted off-device archive
//
// Design: docs/design/2026-09-16-encrypted-backup-archive.md.
//
// The destination folder and the restore source file are chosen by native
// dialogs **from Rust**. The webview never supplies a path, so a compromised
// renderer cannot turn "restore" into a state-injection primitive or
// "back up" into an arbitrary-write one. Same rule as `Container::exports_path`.
// ---------------------------------------------------------------------------

/// Run a native folder picker off the async runtime. `None` means cancelled.
async fn pick_folder<R: Runtime>(app: AppHandle<R>, title: &str) -> Option<std::path::PathBuf> {
    let title = title.to_string();
    tokio::task::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title(title)
            .blocking_pick_folder()
            .and_then(|picked| picked.into_path().ok())
    })
    .await
    .unwrap_or_else(|e| {
        tracing::warn!(error = %e, "folder picker task failed");
        None
    })
}

/// Run a native file picker limited to `*.sourcework-backup`.
async fn pick_archive_file<R: Runtime>(app: AppHandle<R>) -> Option<std::path::PathBuf> {
    tokio::task::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Choose a Sourcework backup")
            .add_filter(
                "Sourcework backup",
                &[format::ARCHIVE_EXTENSION, format::FORMER_ARCHIVE_EXTENSION],
            )
            .blocking_pick_file()
            .and_then(|picked| picked.into_path().ok())
    })
    .await
    .unwrap_or_else(|e| {
        tracing::warn!(error = %e, "file picker task failed");
        None
    })
}

#[tauri::command]
#[specta::specta]
pub async fn plugin_get_archive_status(
    state: State<'_, BackupState>,
) -> Result<ArchiveStatusDto, ApiError> {
    state.archive_service.status().await.map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn plugin_begin_archive_setup(
    state: State<'_, BackupState>,
) -> Result<ArchiveSetupDto, ApiError> {
    state
        .archive_service
        .begin_setup()
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn plugin_confirm_archive_setup(
    request: ConfirmArchiveSetupRequestDto,
    state: State<'_, BackupState>,
) -> Result<ArchiveStatusDto, ApiError> {
    state
        .archive_service
        .confirm_setup(request.confirmations, request.passphrase)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn plugin_choose_archive_destination<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, BackupState>,
) -> Result<ArchiveStatusDto, ApiError> {
    let service = &state.archive_service;

    // Cancelling is not an error and must not disturb what is configured.
    let Some(destination) = pick_folder(app, "Choose a backup folder").await else {
        return service.status().await.map_err(ApiError::from);
    };

    let status = service
        .set_destination(destination)
        .await
        .map_err(ApiError::from)?;

    // A destination means "back up on the schedule"; make sure the ticker is
    // running even when the local auto-backup is switched off.
    if let Err(e) = state.startup_auto_backup_use_case.execute().await {
        tracing::warn!(error = %e, "Archive destination saved but the backup schedule did not start");
    }

    Ok(status)
}

#[tauri::command]
#[specta::specta]
pub async fn plugin_set_archive_keep_count(
    request: SetArchiveKeepCountRequestDto,
    state: State<'_, BackupState>,
) -> Result<ArchiveStatusDto, ApiError> {
    state
        .archive_service
        .set_keep_count(request.keep_count)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn plugin_set_archive_passphrase(
    request: SetArchivePassphraseRequestDto,
    state: State<'_, BackupState>,
) -> Result<ArchiveStatusDto, ApiError> {
    state
        .archive_service
        .set_passphrase(request.passphrase)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn plugin_rotate_recovery_code(
    state: State<'_, BackupState>,
) -> Result<ArchiveSetupDto, ApiError> {
    state
        .archive_service
        .rotate_recovery_code()
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn plugin_disable_archive(
    state: State<'_, BackupState>,
) -> Result<ArchiveStatusDto, ApiError> {
    state
        .archive_service
        .disable()
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn plugin_create_archive_now(
    state: State<'_, BackupState>,
) -> Result<ArchiveRunDto, ApiError> {
    backup::create_archive_impl(state.inner())
        .await
        .map_err(ApiError::from)
}

/// Restore is a conversation, not one call: the first attempt often comes
/// back `needs_secret`, and the UI then re-invokes with the passphrase. The
/// file the user already chose is remembered for the duration, so the picker
/// opens once and only once per restore.
#[tauri::command]
#[specta::specta]
pub async fn plugin_restore_archive<R: Runtime>(
    request: RestoreArchiveRequestDto,
    app: AppHandle<R>,
    state: State<'_, BackupState>,
) -> Result<RestoreArchiveResultDto, ApiError> {
    let service = &state.archive_service;

    let source = match service.remembered_restore_source().await {
        Some(remembered) => remembered,
        None => {
            let Some(picked) = pick_archive_file(app).await else {
                return Ok(backup::cancelled_restore());
            };
            service.remember_restore_source(picked.clone()).await;
            picked
        }
    };

    let result = backup::restore_archive_impl(source, request.secret, state.inner()).await;

    if backup::restore_attempt_is_finished(&result) {
        service.forget_restore_source().await;
    }

    match result {
        Ok(dto) => Ok(dto),
        Err(err) => Err(attach_restart_required_if_closed(
            backup::restore_api_error(err),
            state.inner(),
        )
        .await),
    }
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("backup")
        .invoke_handler(tauri::generate_handler![
            plugin_create_backup,
            plugin_restore_backup,
            plugin_list_backups,
            plugin_export_markdown,
            plugin_export_json,
            plugin_get_archive_status,
            plugin_begin_archive_setup,
            plugin_confirm_archive_setup,
            plugin_choose_archive_destination,
            plugin_set_archive_keep_count,
            plugin_set_archive_passphrase,
            plugin_rotate_recovery_code,
            plugin_disable_archive,
            plugin_create_archive_now,
            plugin_restore_archive,
        ])
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::common::setup_test_container;

    #[tokio::test]
    async fn attach_restart_required_only_marks_closed_database_errors() {
        use sourcework_core::shared::ipc::ErrorCode;
        let container = setup_test_container().await.expect("test container");
        let state = BackupState::from_container(&container);

        let open_err =
            attach_restart_required_if_closed(ApiError::internal("corrupt backup"), &state).await;
        assert_eq!(open_err.code, ErrorCode::InternalError);
        assert_eq!(open_err.details, None);

        state.database.close().await;
        let closed_err = attach_restart_required_if_closed(
            ApiError {
                code: ErrorCode::FileSystemError,
                message: "rename failed".to_string(),
                details: Some("original diagnostic preserved".to_string()),
            },
            &state,
        )
        .await;
        assert_eq!(closed_err.code, ErrorCode::RestartRequired);
        assert_eq!(
            closed_err.details.as_deref(),
            Some("original diagnostic preserved")
        );
    }
}
