//! Web Plugin
//!
//! Web ingestion plugin for web content commands.

use crate::features::web::snapshots::{commands as snapshots, WebPageSnapshotDto};
use crate::{features::web::commands as web_ingest, interfaces::di::states::WebState};
use sourcework_core::application::contracts::settings::{
    KeyServiceDto, SourcesStatusDto, SourcingAddress,
};
use sourcework_core::application::contracts::web::SavedWebArticleDto;
use sourcework_core::shared::ipc::ApiError;
use tauri::{
    plugin::{Builder, TauriPlugin},
    Manager, Runtime, State,
};

#[tauri::command]
#[specta::specta]
pub async fn ingest_web_url(
    url: String,
    space_id: Option<String>,
    conversation_id: Option<String>,
    state: State<'_, WebState>,
) -> Result<web_ingest::WebIngestResponse, ApiError> {
    web_ingest::ingest_web_url(url, space_id, conversation_id, state)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn fetch_url_preview(
    url: String,
    state: State<'_, WebState>,
) -> Result<sourcework_core::application::contracts::web::UrlPreview, ApiError> {
    web_ingest::fetch_url_preview(url, state)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn extract_article(
    url: String,
    state: State<'_, WebState>,
) -> Result<sourcework_core::application::contracts::web::CleanArticle, ApiError> {
    web_ingest::extract_article(url, state)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn read_web_page(
    url: String,
    state: State<'_, WebState>,
) -> Result<web_ingest::WebPageDto, ApiError> {
    web_ingest::read_web_page(url, state)
        .await
        .map_err(ApiError::from)
}

/// The frozen copy of `url` in this conversation, if one was ever requested.
#[tauri::command]
#[specta::specta]
pub async fn get_web_page_snapshot(
    conversation_id: String,
    url: String,
    state: State<'_, WebState>,
) -> Result<Option<WebPageSnapshotDto>, ApiError> {
    snapshots::get_web_page_snapshot(&state.web_page_snapshots, &conversation_id, &url)
        .await
        .map_err(ApiError::from)
}

/// Capture a frozen copy now, or try a failed one again.
#[tauri::command]
#[specta::specta]
pub async fn capture_web_page_snapshot(
    conversation_id: String,
    url: String,
    state: State<'_, WebState>,
) -> Result<WebPageSnapshotDto, ApiError> {
    snapshots::capture_web_page_snapshot(&state.web_page_snapshots, &conversation_id, &url)
        .await
        .map_err(ApiError::from)
}

/// Every frozen copy this conversation has.
#[tauri::command]
#[specta::specta]
pub async fn list_web_page_snapshots(
    conversation_id: String,
    state: State<'_, WebState>,
) -> Result<Vec<WebPageSnapshotDto>, ApiError> {
    snapshots::list_web_page_snapshots(&state.web_page_snapshots, &conversation_id)
        .await
        .map_err(ApiError::from)
}

/// Settings → Search & Indexing → Web Sources: every finder with its need, disclosure, switch, gate
/// and health, and which key services have a key stored (never the key).
#[tauri::command]
#[specta::specta]
pub async fn get_sources_status(
    state: State<'_, WebState>,
) -> Result<SourcesStatusDto, ApiError> {
    Ok(state.web_service.sources_status())
}

/// Store a source-finding key in the keyring; its finders run from the next
/// search. Returns the panel's status, which says only that a key is stored.
#[tauri::command]
#[specta::specta]
pub async fn save_source_key(
    service: KeyServiceDto,
    key: String,
    state: State<'_, WebState>,
) -> Result<SourcesStatusDto, ApiError> {
    crate::features::web::sources::save_key(
        &state.web_service,
        state.settings_repository.as_ref(),
        state.credentials.as_ref(),
        service,
        &key,
    )
    .await
    .map_err(ApiError::from)
}

/// Remove a source-finding key from the keyring; its finders stop.
#[tauri::command]
#[specta::specta]
pub async fn remove_source_key(
    service: KeyServiceDto,
    state: State<'_, WebState>,
) -> Result<SourcesStatusDto, ApiError> {
    crate::features::web::sources::remove_key(
        &state.web_service,
        state.settings_repository.as_ref(),
        state.credentials.as_ref(),
        service,
    )
    .await
    .map_err(ApiError::from)
}

/// The saved web article whose text file is `path`, with its page, title,
/// address and links, or nothing when `path` is not one.
#[tauri::command]
#[specta::specta]
pub async fn saved_web_article(
    path: String,
    state: State<'_, WebState>,
) -> Result<Option<SavedWebArticleDto>, ApiError> {
    Ok(state
        .web_archive
        .saved_article(std::path::Path::new(&path))
        .await
        .map(SavedWebArticleDto::from))
}

/// Settings → Search & Indexing → Web Sources: whether `value` is an address the setting `field`
/// accepts, by the rule the settings check applies on save.
#[tauri::command]
#[specta::specta]
pub async fn check_sourcing_address(
    field: SourcingAddress,
    value: String,
) -> Result<bool, ApiError> {
    Ok(field.accepts(&value))
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("web")
        .setup(|app, _api| {
            let state = app.state::<WebState>().inner().clone();
            // Registration settles snapshot jobs the last process left
            // running, then starts delivering saved work.
            tauri::async_runtime::block_on(
                state
                    .jobs
                    .register_all(vec![state.web_page_snapshots.job_kind()]),
            );
            // The configured finders load after boot, so startup never blocks
            // window display on sequential keychain IPCs; searches wait for
            // them. Setup has no ambient runtime, hence the explicit handle.
            state.load_source_finders_at_launch(tauri::async_runtime::handle().inner());
            // The scheme handler resolves the service from managed state (not the container).
            app.manage(state.web_page_snapshots.clone());
            app.manage(state.chat_images_service.clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            ingest_web_url,
            fetch_url_preview,
            extract_article,
            read_web_page,
            get_web_page_snapshot,
            capture_web_page_snapshot,
            list_web_page_snapshots,
            get_sources_status,
            save_source_key,
            remove_source_key,
            saved_web_article,
            check_sourcing_address,
        ])
        .build()
}
