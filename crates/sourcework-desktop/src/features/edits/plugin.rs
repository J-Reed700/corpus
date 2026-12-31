//! Edits plugin: unified IPC commands backed by `ContentEdits`.

use crate::interfaces::di::states::EditsState;
use sourcework_core::shared::edits::{
    ContentEditHistory, ContentEditOutcome, ContentEditPreview, ContentEditQuery,
    ContentEditRequest, ContentEditSummary, ContentRef, EditableContent, RevertContentEditRequest,
};
use sourcework_core::shared::ipc::ApiError;
use tauri::{
    plugin::{Builder, TauriPlugin},
    Runtime, State,
};

#[tauri::command]
#[specta::specta]
pub async fn open_content_edit(
    content: ContentRef,
    state: State<'_, EditsState>,
) -> Result<EditableContent, ApiError> {
    Ok(state.content_edits.open(&content).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn preview_content_edit(
    request: ContentEditRequest,
    state: State<'_, EditsState>,
) -> Result<ContentEditPreview, ApiError> {
    Ok(state.content_edits.preview(&request).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn apply_content_edit(
    request: ContentEditRequest,
    state: State<'_, EditsState>,
) -> Result<ContentEditOutcome, ApiError> {
    Ok(state.content_edits.apply(&request).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn revert_content_edit(
    request: RevertContentEditRequest,
    state: State<'_, EditsState>,
) -> Result<ContentEditOutcome, ApiError> {
    Ok(state.content_edits.revert(&request).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn get_content_edit_history(
    content: ContentRef,
    state: State<'_, EditsState>,
) -> Result<ContentEditHistory, ApiError> {
    Ok(state.content_edits.history(&content).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn list_content_edits(
    query: ContentEditQuery,
    state: State<'_, EditsState>,
) -> Result<Vec<ContentEditSummary>, ApiError> {
    Ok(state.content_edits.list(&query).await?)
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("edits")
        .invoke_handler(tauri::generate_handler![
            open_content_edit,
            preview_content_edit,
            apply_content_edit,
            revert_content_edit,
            get_content_edit_history,
            list_content_edits,
        ])
        .build()
}
