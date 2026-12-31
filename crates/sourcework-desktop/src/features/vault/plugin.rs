//! Tauri commands for the vault. Settings live in the generic settings
//! plugin; writer/watcher run in the background.

use tauri::{
    plugin::{Builder, TauriPlugin},
    Runtime, State,
};

use crate::features::vault::events::VaultConflictDto;
use crate::features::vault::watcher::RescanSummary;
use crate::interfaces::di::states::VaultState;
use sourcework_core::shared::ipc::ApiError;

#[tauri::command]
#[specta::specta]
pub async fn rescan_vault(state: State<'_, VaultState>) -> Result<RescanSummary, ApiError> {
    state.rescan_vault().await.map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn list_vault_conflicts(
    state: State<'_, VaultState>,
) -> Result<Vec<VaultConflictDto>, ApiError> {
    state.list_vault_conflicts().await.map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn dismiss_vault_conflicts(
    state: State<'_, VaultState>,
    ids: Vec<String>,
) -> Result<(), ApiError> {
    state
        .dismiss_vault_conflicts(ids)
        .await
        .map_err(ApiError::from)
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("vault")
        .invoke_handler(tauri::generate_handler![
            rescan_vault,
            list_vault_conflicts,
            dismiss_vault_conflicts
        ])
        .build()
}
