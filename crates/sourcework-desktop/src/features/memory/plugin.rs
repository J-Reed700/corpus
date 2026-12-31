//! Tauri plugin (`memory`) exposing the global Memory Workspace commands.

use crate::features::memory::commands;
use crate::features::memory::dto::{
    MemoryBulkCommandRequestDto, MemoryBulkCommandResultDto, MemoryCatalogPageDto,
    MemoryCatalogRequestDto, MemoryCommandRequestDto, MemoryCreateRequestDto, MemoryDetailDto,
    MemoryMutationResultDto, MemorySummaryCountsDto, MemoryTargetsDto,
};
use crate::interfaces::di::states::MemoryState;
use sourcework_core::shared::ipc::ApiError;
use tauri::{
    plugin::{Builder, TauriPlugin},
    Runtime, State,
};

#[tauri::command]
#[specta::specta]
pub async fn memory_list_catalog(
    request: Option<MemoryCatalogRequestDto>,
    state: State<'_, MemoryState>,
) -> Result<MemoryCatalogPageDto, ApiError> {
    commands::memory_list_catalog_impl(&state.database, request)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn memory_get_summary_counts(
    state: State<'_, MemoryState>,
) -> Result<MemorySummaryCountsDto, ApiError> {
    commands::memory_get_summary_counts_impl(&state.database)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn memory_list_targets(
    state: State<'_, MemoryState>,
) -> Result<MemoryTargetsDto, ApiError> {
    commands::memory_list_targets_impl(&state.database)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn memory_get_detail(
    memory_id: String,
    state: State<'_, MemoryState>,
) -> Result<MemoryDetailDto, ApiError> {
    commands::memory_get_detail_impl(&state.database, memory_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn memory_create(
    request: MemoryCreateRequestDto,
    state: State<'_, MemoryState>,
) -> Result<MemoryMutationResultDto, ApiError> {
    let saved = commands::memory_create_impl(
        &state.database,
        state.hub_spoke_trigger.as_ref(),
        request,
    )
    .await
    .map_err(ApiError::from)?;
    state.index_saved_memory(&saved.item_id).await;
    Ok(saved)
}

#[tauri::command]
#[specta::specta]
pub async fn memory_apply_command(
    request: MemoryCommandRequestDto,
    state: State<'_, MemoryState>,
) -> Result<MemoryMutationResultDto, ApiError> {
    let writes_text = request.action.trim() == "correct";
    let saved = commands::memory_apply_command_impl(
        &state.database,
        state.hub_spoke_trigger.as_ref(),
        request,
    )
    .await
    .map_err(ApiError::from)?;
    if writes_text {
        state.index_saved_memory(&saved.item_id).await;
    }
    Ok(saved)
}

#[tauri::command]
#[specta::specta]
pub async fn memory_bulk_command(
    request: MemoryBulkCommandRequestDto,
    state: State<'_, MemoryState>,
) -> Result<MemoryBulkCommandResultDto, ApiError> {
    commands::memory_bulk_command_impl(
        &state.database,
        state.hub_spoke_trigger.as_ref(),
        request,
    )
    .await
    .map_err(ApiError::from)
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("memory")
        .invoke_handler(tauri::generate_handler![
            memory_list_catalog,
            memory_get_summary_counts,
            memory_list_targets,
            memory_get_detail,
            memory_create,
            memory_apply_command,
            memory_bulk_command,
        ])
        .build()
}
