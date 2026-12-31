//! Favorites Plugin - Favorite documents management
//!
//! Migrated from ipc/domains/favorites.rs as part of Operation Scorched Earth Batch 2

use crate::features::favorites::commands as favorites;
use crate::interfaces::di::states::FavoritesState;
use sourcework_core::shared::ipc::ApiError;
use tauri::{
    plugin::{Builder, TauriPlugin},
    Runtime, State,
};

pub use crate::features::favorites::commands::FavoriteDocument;

#[tauri::command]
#[specta::specta]
pub async fn add_favorite(
    document_id: String,
    state: State<'_, FavoritesState>,
) -> Result<(), ApiError> {
    favorites::add_favorite_impl(state.inner(), document_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn remove_favorite(
    document_id: String,
    state: State<'_, FavoritesState>,
) -> Result<(), ApiError> {
    favorites::remove_favorite_impl(state.inner(), document_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn get_favorites(
    state: State<'_, FavoritesState>,
) -> Result<Vec<FavoriteDocument>, ApiError> {
    favorites::get_favorites_impl(state.inner())
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn is_favorite(
    document_id: String,
    state: State<'_, FavoritesState>,
) -> Result<bool, ApiError> {
    favorites::is_favorite_impl(state.inner(), document_id)
        .await
        .map_err(ApiError::from)
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("favorites")
        .invoke_handler(tauri::generate_handler![
            add_favorite,
            remove_favorite,
            get_favorites,
            is_favorite,
        ])
        .build()
}
