//! Mention Plugin - Document mention management
//!
//! Provides commands for extracting, searching, and managing mentions (entity references) in documents.

use crate::features::mentions::dto::{
    BacklinksResultDto, ExtractMentionsResultDto, GetMentionsForDocumentResultDto, MentionDto,
    SearchMentionsResultDto,
};
use crate::interfaces::di::states::MentionsState;
use sourcework_core::shared::ipc::ApiError;
use tauri::{
    plugin::{Builder, TauriPlugin},
    Runtime, State,
};

#[tauri::command]
#[specta::specta]
pub async fn extract_mentions(
    document_id: String,
    content: String,
    state: State<'_, MentionsState>,
) -> Result<ExtractMentionsResultDto, ApiError> {
    state
        .extract_mentions_use_case
        .execute(document_id, content)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn search_mentions(
    query: String,
    limit: Option<i64>,
    state: State<'_, MentionsState>,
) -> Result<SearchMentionsResultDto, ApiError> {
    state
        .search_mentions_use_case
        .execute(query, limit)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn get_mentions_for_document(
    document_id: String,
    state: State<'_, MentionsState>,
) -> Result<GetMentionsForDocumentResultDto, ApiError> {
    state
        .get_mentions_for_document_use_case
        .execute(document_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn get_backlinks_for_mention(
    mention_name: String,
    state: State<'_, MentionsState>,
) -> Result<BacklinksResultDto, ApiError> {
    state
        .get_backlinks_use_case
        .execute(mention_name)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn get_mentions_by_type(
    mention_type: String,
    state: State<'_, MentionsState>,
) -> Result<Vec<MentionDto>, ApiError> {
    state
        .get_mentions_by_type_use_case
        .execute(mention_type)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn create_mention(
    name: String,
    mention_type: String,
    metadata: Option<String>,
    state: State<'_, MentionsState>,
) -> Result<MentionDto, ApiError> {
    state
        .create_mention_use_case
        .execute(name, mention_type, metadata)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn delete_mention(
    mention_id: String,
    state: State<'_, MentionsState>,
) -> Result<(), ApiError> {
    state
        .delete_mention_use_case
        .execute(mention_id)
        .await
        .map_err(ApiError::from)
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("mention")
        .invoke_handler(tauri::generate_handler![
            extract_mentions,
            search_mentions,
            get_mentions_for_document,
            get_backlinks_for_mention,
            get_mentions_by_type,
            create_mention,
            delete_mention,
        ])
        .build()
}
