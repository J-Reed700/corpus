//! Indexing commands.
//!
//! The file plugin's indexing commands: thin adapters from IPC onto the
//! indexing feature's command implementations. The file plugin registers
//! them, so their invoke names keep the `plugin:file|` prefix.

use crate::features::indexing::commands as indexing_commands;
use crate::features::indexing::dto::{IndexFileResponseDto, IndexingStatsDto};
use crate::features::indexing::use_cases::rename_document::RenameDocumentResponseDto;
use crate::interfaces::di::states::IndexingCommandState;
use sourcework_core::shared::ipc::{ApiError, ErrorCode};
use tauri::State;

fn unwrap_api_result<T>(result: sourcework_core::shared::ipc::ApiResult<T>) -> Result<T, ApiError> {
    result.into_result()
}

#[tauri::command]
#[specta::specta]
pub async fn index_file(
    path: String,
    space_id: Option<String>,
    state: State<'_, IndexingCommandState>,
) -> Result<IndexFileResponseDto, ApiError> {
    let result =
        indexing_commands::index_file_with_settings_impl(state.inner(), path, space_id).await;
    unwrap_api_result(result)
}

#[tauri::command]
#[specta::specta]
pub async fn index_directory(
    path: String,
    recursive: bool,
    space_id: Option<String>,
    state: State<'_, IndexingCommandState>,
) -> Result<(), ApiError> {
    let result = indexing_commands::index_directory_with_settings_impl(
        state.inner(),
        path,
        recursive,
        space_id,
    )
    .await;
    unwrap_api_result(result)?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn remove_indexed_file(
    path: String,
    state: State<'_, IndexingCommandState>,
) -> Result<(), ApiError> {
    // 1. Find document ID by path
    let maybe_id = state
        .document_repository
        .find_id_by_path(&path)
        .await
        .map_err(ApiError::from)?;

    if let Some(doc_id) = maybe_id {
        // 2. Delete using implementation (now returns ApiResult)
        let result = indexing_commands::delete_document_impl(state.inner(), doc_id).await;
        unwrap_api_result(result)
    } else {
        // Idempotent success
        Ok(())
    }
}

#[tauri::command]
#[specta::specta]
pub async fn get_indexing_stats(
    state: State<'_, IndexingCommandState>,
) -> Result<IndexingStatsDto, ApiError> {
    let result = indexing_commands::get_indexing_stats_impl(state.inner()).await;
    unwrap_api_result(result)
}

#[tauri::command]
#[specta::specta]
pub async fn get_index_progress(
    state: State<'_, IndexingCommandState>,
) -> Result<indexing_commands::IndexProgress, ApiError> {
    let result = indexing_commands::get_index_progress_impl(state.inner()).await;
    unwrap_api_result(result)
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_indexing(state: State<'_, IndexingCommandState>) -> Result<(), ApiError> {
    let result = indexing_commands::cancel_indexing_impl(state.inner()).await;
    unwrap_api_result(result)
}

#[tauri::command]
#[specta::specta]
pub async fn pause_indexing(state: State<'_, IndexingCommandState>) -> Result<(), ApiError> {
    let result = indexing_commands::pause_indexing_impl(state.inner()).await;
    unwrap_api_result(result)
}

#[tauri::command]
#[specta::specta]
pub async fn resume_indexing(state: State<'_, IndexingCommandState>) -> Result<(), ApiError> {
    let result = indexing_commands::resume_indexing_impl(state.inner()).await;
    unwrap_api_result(result)
}

#[tauri::command]
#[specta::specta]
pub async fn clear_indexing_failure(
    path: String,
    state: State<'_, IndexingCommandState>,
) -> Result<(), ApiError> {
    let result = indexing_commands::clear_indexing_failure_impl(state.inner(), path).await;
    unwrap_api_result(result)
}

#[tauri::command]
#[specta::specta]
pub async fn reindex_file(
    path: String,
    state: State<'_, IndexingCommandState>,
) -> Result<(), ApiError> {
    // 1. Find document ID by path
    let maybe_id = state
        .document_repository
        .find_id_by_path(&path)
        .await
        .map_err(ApiError::from)?;

    if let Some(doc_id) = maybe_id {
        // 2. Reindex using implementation (now returns ApiResult)
        let result = indexing_commands::reindex_document_impl(state.inner(), doc_id).await;
        unwrap_api_result(result).map(|_| ())
    } else {
        Err(ApiError {
            code: ErrorCode::NotFound,
            message: format!("Document not found for path: {}", path),
            details: None,
        })
    }
}

#[tauri::command]
#[specta::specta]
pub async fn delete_document(
    document_id: String,
    state: State<'_, IndexingCommandState>,
) -> Result<(), ApiError> {
    let result = indexing_commands::delete_document_impl(state.inner(), document_id).await;
    unwrap_api_result(result)
}

#[tauri::command]
#[specta::specta]
pub async fn rename_document(
    document_id: String,
    new_name: String,
    state: State<'_, IndexingCommandState>,
) -> Result<RenameDocumentResponseDto, ApiError> {
    let result =
        indexing_commands::rename_document_impl(state.inner(), document_id, new_name).await;
    unwrap_api_result(result)
}
