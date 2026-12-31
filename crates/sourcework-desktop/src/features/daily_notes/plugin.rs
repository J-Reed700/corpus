//! Daily Notes Workspace Plugin
//!
//! Provides persistent SQLite-backed CRUD operations for the Daily Notes workspace.

use crate::features::daily_notes::commands::{
    capture_reference_impl, create_workspace_note_impl, delete_workspace_note_impl,
    get_daily_notes_range_impl, get_next_daily_note_impl, get_previous_daily_note_impl,
    get_today_note_impl, list_workspace_notes_impl, quick_capture_impl,
    update_daily_note_content_impl, update_workspace_note_impl, CaptureReferenceRequestDto,
    CaptureReferenceResultDto, CreateWorkspaceNoteRequestDto, DailyNoteCompatDto,
    DailyNoteCursorRequestDto, DailyNotesRangeRequestDto, DeleteWorkspaceNoteRequestDto,
    ListWorkspaceNotesRequestDto, ListWorkspaceNotesResponseDto, QuickCaptureResultDto,
    UpdateDailyNoteContentRequestDto,
};
use crate::interfaces::di::states::DailyNotesState;
use sourcework_core::application::contracts::notes::WorkspaceNoteDto;
use sourcework_core::application::contracts::sources::SourceDto;
use sourcework_core::shared::ipc::ApiError;
use tauri::{
    plugin::{Builder, TauriPlugin},
    Runtime, State,
};

#[tauri::command]
#[specta::specta]
pub async fn capture_reference(
    request: CaptureReferenceRequestDto,
    state: State<'_, DailyNotesState>,
) -> Result<CaptureReferenceResultDto, ApiError> {
    capture_reference_impl(state.inner(), request)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn list_workspace_notes(
    request: Option<ListWorkspaceNotesRequestDto>,
    state: State<'_, DailyNotesState>,
) -> Result<ListWorkspaceNotesResponseDto, ApiError> {
    let journal_id = request.and_then(|request| request.journal_id);
    let notes = list_workspace_notes_impl(state.inner(), journal_id.as_deref())
        .await
        .map_err(ApiError::from)?;
    Ok(ListWorkspaceNotesResponseDto { notes })
}

#[tauri::command]
#[specta::specta]
pub async fn create_workspace_note(
    request: CreateWorkspaceNoteRequestDto,
    state: State<'_, DailyNotesState>,
) -> Result<WorkspaceNoteDto, ApiError> {
    create_workspace_note_impl(state.inner(), request)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn update_workspace_note(
    note: WorkspaceNoteDto,
    state: State<'_, DailyNotesState>,
) -> Result<WorkspaceNoteDto, ApiError> {
    update_workspace_note_impl(state.inner(), note)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn delete_workspace_note(
    request: DeleteWorkspaceNoteRequestDto,
    state: State<'_, DailyNotesState>,
) -> Result<(), ApiError> {
    delete_workspace_note_impl(state.inner(), request)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn get_today_note(
    state: State<'_, DailyNotesState>,
) -> Result<DailyNoteCompatDto, ApiError> {
    get_today_note_impl(state.inner())
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn quick_capture(
    content: String,
    sources: Option<Vec<SourceDto>>,
    conversation_ids: Option<Vec<String>>,
    state: State<'_, DailyNotesState>,
) -> Result<QuickCaptureResultDto, ApiError> {
    quick_capture_impl(state.inner(), content, sources, conversation_ids)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn get_daily_notes_range(
    request: DailyNotesRangeRequestDto,
    state: State<'_, DailyNotesState>,
) -> Result<Vec<DailyNoteCompatDto>, ApiError> {
    get_daily_notes_range_impl(state.inner(), request)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn get_previous_daily_note(
    request: DailyNoteCursorRequestDto,
    state: State<'_, DailyNotesState>,
) -> Result<Option<DailyNoteCompatDto>, ApiError> {
    get_previous_daily_note_impl(state.inner(), request)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn get_next_daily_note(
    request: DailyNoteCursorRequestDto,
    state: State<'_, DailyNotesState>,
) -> Result<Option<DailyNoteCompatDto>, ApiError> {
    get_next_daily_note_impl(state.inner(), request)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn update_daily_note_content(
    request: UpdateDailyNoteContentRequestDto,
    state: State<'_, DailyNotesState>,
) -> Result<(), ApiError> {
    update_daily_note_content_impl(state.inner(), request)
        .await
        .map_err(ApiError::from)
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("dailynotes")
        .invoke_handler(tauri::generate_handler![
            get_today_note,
            quick_capture,
            capture_reference,
            get_daily_notes_range,
            get_previous_daily_note,
            get_next_daily_note,
            update_daily_note_content,
            list_workspace_notes,
            create_workspace_note,
            update_workspace_note,
            delete_workspace_note,
        ])
        .build()
}
