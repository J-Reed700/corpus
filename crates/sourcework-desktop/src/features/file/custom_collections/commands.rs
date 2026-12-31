use crate::features::file::custom_collections::dto::{
    CreateCustomCollectionRequest, CustomCollectionDto,
};
use crate::features::file::custom_collections::repository::CustomCollectionsRepository;
use crate::interfaces::di::states::FileState;
use sourcework_core::shared::ipc::ApiError;
use tauri::State;

#[tauri::command]
#[specta::specta]
pub async fn list_custom_collections(
    state: State<'_, FileState>,
) -> std::result::Result<Vec<CustomCollectionDto>, ApiError> {
    CustomCollectionsRepository::new(state.database.clone())
        .list()
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn create_custom_collection(
    request: CreateCustomCollectionRequest,
    state: State<'_, FileState>,
) -> std::result::Result<String, ApiError> {
    CustomCollectionsRepository::new(state.database.clone())
        .create(request)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn rename_custom_collection(
    collection_id: String,
    name: String,
    state: State<'_, FileState>,
) -> std::result::Result<(), ApiError> {
    CustomCollectionsRepository::new(state.database.clone())
        .rename(&collection_id, &name)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn move_custom_collection(
    collection_id: String,
    parent_id: Option<String>,
    state: State<'_, FileState>,
) -> std::result::Result<(), ApiError> {
    CustomCollectionsRepository::new(state.database.clone())
        .move_to(&collection_id, parent_id.as_deref())
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn delete_custom_collection(
    collection_id: String,
    state: State<'_, FileState>,
) -> std::result::Result<(), ApiError> {
    CustomCollectionsRepository::new(state.database.clone())
        .delete(&collection_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn add_documents_to_custom_collection(
    collection_id: String,
    document_ids: Vec<String>,
    state: State<'_, FileState>,
) -> std::result::Result<(), ApiError> {
    CustomCollectionsRepository::new(state.database.clone())
        .add_documents(&collection_id, &document_ids)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn remove_documents_from_custom_collection(
    collection_id: String,
    document_ids: Vec<String>,
    state: State<'_, FileState>,
) -> std::result::Result<(), ApiError> {
    CustomCollectionsRepository::new(state.database.clone())
        .remove_documents(&collection_id, &document_ids)
        .await
        .map_err(ApiError::from)
}
