//! The `explorer` Tauri plugin. Filesystem work runs on the blocking pool:
//! a search may take its full two seconds and must not stall the runtime.

use super::index::dto::FolderIndexStatusDto;
use super::index::manager::FolderIndexManager;
use super::{dto::*, edit, folders, fs};
use crate::interfaces::di::states::ExplorerState;
use sourcework_core::shared::fs::scope::Scope;
use sourcework_core::shared::{ipc::ApiError, AppError};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::{
    plugin::{Builder, TauriPlugin},
    AppHandle, Manager, Runtime, State,
};
use tauri_plugin_dialog::DialogExt;

/// Carries the open folder's `FolderIndexStatusDto` when the watcher's
/// updates move it. Builds report on `jobs://status`.
pub const FOLDER_CHANGED_EVENT: &str = "explorer://folder-changed";

/// Default result page size when a viewer search omits `max_results`; callers
/// may request larger batches without an arbitrary ceiling.
const DEFAULT_SEARCH_RESULTS: u32 = 200;

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> sourcework_core::shared::Result<T> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| {
            ApiError::from(AppError::InternalError(format!(
                "Explorer task failed: {e}"
            )))
        })?
        .map_err(ApiError::from)
}

async fn open_safe_explorer_scope(
    root: String,
    data_dir: std::path::PathBuf,
) -> Result<Scope, ApiError> {
    blocking(move || {
        let scope = Scope::open(&root)?;
        sourcework_core::shared::fs::confinement::reject_sensitive_root(
            scope.root(),
            Some(&data_dir),
        )?;
        Ok(scope)
    })
    .await
}

async fn is_known_explorer_root(
    database: &sourcework_runtime::persistence::Database,
    canonical_root: &str,
) -> Result<bool, ApiError> {
    folders::is_known(database, canonical_root)
        .await
        .map_err(ApiError::from)
}

async fn is_authorized_explorer_root(
    state: &ExplorerState,
    canonical_root: &str,
) -> Result<bool, ApiError> {
    if is_known_explorer_root(&state.database, canonical_root).await? {
        return Ok(true);
    }
    state
        .git_review
        .has_review_for_root(canonical_root)
        .await
        .map_err(ApiError::from)
}

/// Validates `root` once against `Scope::open` and `reject_sensitive_root(..., Some(data_dir))`,
/// then enforces that the canonical root is already authorized (recorded in `explorer_folders`
/// via the native OS picker).
#[cfg(test)]
async fn open_known_explorer_scope_for_db(
    database: &sourcework_runtime::persistence::Database,
    data_dir: std::path::PathBuf,
    root: String,
) -> Result<Scope, ApiError> {
    let scope = open_safe_explorer_scope(root, data_dir).await?;
    if !is_known_explorer_root(database, &scope.root_string()).await? {
        return Err(ApiError::from(AppError::PermissionDenied(
            "Sourcework only accesses folders you've opened in Explorer.".to_string(),
        )));
    }
    Ok(scope)
}

async fn open_known_explorer_scope(state: &ExplorerState, root: String) -> Result<Scope, ApiError> {
    let scope = open_safe_explorer_scope(root, state.data_dir.clone()).await?;
    if !is_authorized_explorer_root(state, &scope.root_string()).await? {
        return Err(ApiError::from(AppError::PermissionDenied(
            "Sourcework only accesses folders you've opened in Explorer.".to_string(),
        )));
    }
    Ok(scope)
}

/// Opens the platform's native OS folder picker from Rust, validates the chosen
/// directory against sensitive-root rules, records it as a known Explorer root,
/// and returns its canonical root descriptor. Returns `None` when cancelled.
///
/// This is the sole entry point that records a newly chosen arbitrary directory
/// into `explorer_folders`; webview-supplied paths cannot self-authorize.
#[tauri::command]
#[specta::specta]
pub async fn explorer_pick_folder<R: Runtime>(
    app: AppHandle<R>,
    default_path: Option<String>,
    state: State<'_, ExplorerState>,
) -> Result<Option<ExplorerRootDto>, ApiError> {
    let picked = tokio::task::spawn_blocking(move || {
        let mut dialog = app.dialog().file().set_title("Choose a folder");
        if let Some(dir) = default_path
            .as_deref()
            .map(str::trim)
            .filter(|dir| !dir.is_empty())
        {
            let candidate = std::path::Path::new(dir);
            // repository-barrier-allow: verify the UI's suggested initial directory exists before seeding the OS dialog.
            if candidate.is_dir() {
                dialog = dialog.set_directory(candidate);
            }
        }
        dialog
            .blocking_pick_folder()
            .and_then(|picked| picked.into_path().ok())
    })
    .await
    .map_err(|error| {
        ApiError::from(AppError::InternalError(format!(
            "Folder picker task failed: {error}"
        )))
    })?;

    let Some(picked_path) = picked else {
        return Ok(None);
    };
    let root = picked_path.to_string_lossy().into_owned();
    let scope = open_safe_explorer_scope(root, state.data_dir.clone()).await?;
    folders::record_open(&state.database, &scope.root_string())
        .await
        .map_err(ApiError::from)?;
    Ok(Some(ExplorerRootDto {
        root: scope.root_string(),
        name: scope.name(),
    }))
}

#[tauri::command]
#[specta::specta]
pub async fn explorer_resolve_root(
    path: String,
    state: State<'_, ExplorerState>,
) -> Result<ExplorerRootDto, ApiError> {
    let scope = open_known_explorer_scope(state.inner(), path).await?;
    Ok(ExplorerRootDto {
        root: scope.root_string(),
        name: scope.name(),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn explorer_list_dir(
    root: String,
    path: String,
    state: State<'_, ExplorerState>,
) -> Result<ExplorerListingDto, ApiError> {
    let scope = open_known_explorer_scope(state.inner(), root).await?;
    blocking(move || fs::list_dir(&scope, &path)).await
}

/// Raw binary IPC payload for Explorer file previews, exposed to Specta as
/// `ArrayBuffer` (matching `plugin:file|read_file_bytes`).
pub struct ExplorerBinaryResponse(tauri::ipc::Response);

impl ExplorerBinaryResponse {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(tauri::ipc::Response::new(bytes))
    }
}

impl tauri::ipc::IpcResponse for ExplorerBinaryResponse {
    fn body(self) -> tauri::Result<tauri::ipc::InvokeResponseBody> {
        self.0.body()
    }
}

impl specta::Type for ExplorerBinaryResponse {
    fn inline(_type_map: &mut specta::TypeMap, _generics: specta::Generics) -> specta::DataType {
        specta::datatype::GenericType::from(std::borrow::Cow::Borrowed("ArrayBuffer")).into()
    }
}

#[tauri::command]
#[specta::specta]
pub async fn explorer_read_file(
    root: String,
    path: String,
    state: State<'_, ExplorerState>,
) -> Result<ExplorerFileDto, ApiError> {
    let scope = open_known_explorer_scope(state.inner(), root).await?;
    blocking(move || fs::read_file(&scope, &path)).await
}

/// Reads raw binary bytes for a file inside an opened Explorer folder root
/// (images, PDFs, DOCX) with Explorer's known-folder, root-containment, and
/// symlink checks.
#[tauri::command]
#[specta::specta]
pub async fn explorer_read_file_bytes(
    root: String,
    path: String,
    state: State<'_, ExplorerState>,
) -> Result<ExplorerBinaryResponse, ApiError> {
    let scope = open_known_explorer_scope(state.inner(), root).await?;
    let bytes = blocking(move || fs::read_file_bytes(&scope, &path)).await?;
    Ok(ExplorerBinaryResponse::new(bytes))
}

/// Saves the text of an edited file, if the file is still the version the
/// editor started from (`expected_fingerprint`); otherwise writes nothing and
/// returns the disk's version. Only a folder in the Explorer's list can be
/// written to.
#[tauri::command]
#[specta::specta]
pub async fn explorer_save_file(
    root: String,
    path: String,
    expected_fingerprint: String,
    text: String,
    state: State<'_, ExplorerState>,
) -> Result<SaveOutcomeDto, ApiError> {
    let scope = open_known_explorer_scope(state.inner(), root).await?;
    blocking(move || edit::save_file(&scope, true, &path, &expected_fingerprint, &text)).await
}

/// The files in the folder a path from an answer most likely means: the path
/// itself when it exists, else files whose path ends with it, else files of
/// the same name. Empty when none match.
#[tauri::command]
#[specta::specta]
pub async fn explorer_locate_file(
    root: String,
    path: String,
    state: State<'_, ExplorerState>,
) -> Result<Vec<String>, ApiError> {
    let scope = open_known_explorer_scope(state.inner(), root).await?;
    blocking(move || fs::locate_file(&scope, &path)).await
}

/// Searches the folder's text to its end. A newer search stops this one, whose
/// answer the panel no longer shows.
#[tauri::command]
#[specta::specta]
pub async fn explorer_search(
    root: String,
    query: String,
    regex: bool,
    path_prefix: Option<String>,
    max_results: Option<u32>,
    state: State<'_, ExplorerState>,
) -> Result<ExplorerSearchResultDto, ApiError> {
    let searches = Arc::clone(&state.searches);
    let this_search = searches.fetch_add(1, Ordering::Relaxed) + 1;
    let scope = open_known_explorer_scope(state.inner(), root).await?;
    blocking(move || {
        fs::search_unless(
            &scope,
            &fs::SearchRequest {
                query: &query,
                regex,
                path_prefix: path_prefix.as_deref(),
                max_results: max_results.unwrap_or(DEFAULT_SEARCH_RESULTS).max(1) as usize,
            },
            || searches.load(Ordering::Relaxed) != this_search,
        )
    })
    .await
}

/// Binds a conversation to a folder (stored canonical) or, with `None`,
/// unbinds it.
#[tauri::command]
#[specta::specta]
pub async fn set_conversation_explorer_root(
    conversation_id: String,
    root: Option<String>,
    state: State<'_, ExplorerState>,
) -> Result<(), ApiError> {
    let canonical = match root {
        Some(root) => Some(
            open_known_explorer_scope(state.inner(), root)
                .await?
                .root_string(),
        ),
        None => None,
    };
    folders::bind_thread(&state.database, &conversation_id, canonical.as_deref())
        .await
        .map_err(ApiError::from)
}

/// The app's folder index manager, which the composition root owns.
fn index_manager(state: &ExplorerState) -> Result<Arc<FolderIndexManager>, ApiError> {
    state.folder_index.clone().ok_or_else(|| {
        ApiError::from(AppError::ServiceNotAvailable(
            "The folder index is not available.".into(),
        ))
    })
}

/// Opens the folder's index and starts or resumes indexing it. Any other
/// open folder is closed first.
///
/// The folder must already be authorized (chosen through `explorer_pick_folder`
/// or backed by an existing review root); this command never self-authorizes
/// arbitrary webview-supplied paths.
#[tauri::command]
#[specta::specta]
pub async fn explorer_index_open(
    root: String,
    state: State<'_, ExplorerState>,
) -> Result<FolderIndexStatusDto, ApiError> {
    let scope = open_known_explorer_scope(state.inner(), root).await?;
    let canonical = scope.root_string();
    if let Err(error) = folders::record_open(&state.database, &canonical).await {
        tracing::warn!(%error, "Could not update Explorer folder last_opened_at");
    }
    index_manager(&state)?
        .open(&canonical)
        .await
        .map_err(ApiError::from)
}

/// Closes the open folder's index: its watcher, task and database.
#[tauri::command]
#[specta::specta]
pub async fn explorer_index_close(state: State<'_, ExplorerState>) -> Result<(), ApiError> {
    index_manager(&state)?.close().await;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn explorer_index_status(
    root: String,
    state: State<'_, ExplorerState>,
) -> Result<FolderIndexStatusDto, ApiError> {
    let scope = open_known_explorer_scope(state.inner(), root).await?;
    index_manager(&state)?
        .status(&scope.root_string())
        .await
        .map_err(ApiError::from)
}

/// Wipes the folder's index and starts over.
#[tauri::command]
#[specta::specta]
pub async fn explorer_index_rebuild(
    root: String,
    state: State<'_, ExplorerState>,
) -> Result<FolderIndexStatusDto, ApiError> {
    let scope = open_known_explorer_scope(state.inner(), root).await?;
    index_manager(&state)?
        .rebuild(&scope.root_string())
        .await
        .map_err(ApiError::from)
}

/// The folders list: pinned first, then the most recently opened, each with
/// its threads and what its index holds.
#[tauri::command]
#[specta::specta]
pub async fn explorer_folders_list(
    state: State<'_, ExplorerState>,
) -> Result<ExplorerFolderListDto, ApiError> {
    let manager = index_manager(&state)?;
    folders::list(&state.database, &manager)
        .await
        .map_err(ApiError::from)
}

/// Renames a folder in the list; an empty name goes back to its own.
#[tauri::command]
#[specta::specta]
pub async fn explorer_folder_rename(
    root: String,
    name: String,
    state: State<'_, ExplorerState>,
) -> Result<(), ApiError> {
    folders::rename(&state.database, &root, &name)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn explorer_folder_set_pinned(
    root: String,
    pinned: bool,
    state: State<'_, ExplorerState>,
) -> Result<(), ApiError> {
    folders::set_pinned(&state.database, &root, pinned)
        .await
        .map_err(ApiError::from)
}

/// Remembers the thread the folder's chat is showing, so reopening the
/// folder lands on it. The thread must be bound to the folder.
#[tauri::command]
#[specta::specta]
pub async fn explorer_folder_set_last_thread(
    root: String,
    conversation_id: String,
    state: State<'_, ExplorerState>,
) -> Result<(), ApiError> {
    folders::remember_thread(&state.database, &root, &conversation_id)
        .await
        .map_err(ApiError::from)
}

/// Sets a folder's system prompt and the space its threads belong to; an
/// empty prompt is none, and General is the default space. The folder's
/// threads move to the space. Returns how many threads moved.
#[tauri::command]
#[specta::specta]
pub async fn explorer_folder_set_settings(
    root: String,
    instructions: String,
    space_id: String,
    state: State<'_, ExplorerState>,
) -> Result<u32, ApiError> {
    let moved = folders::set_settings(&state.database, &root, &instructions, &space_id)
        .await
        .map_err(ApiError::from)?;
    Ok(u32::try_from(moved).unwrap_or(u32::MAX))
}

/// Deletes the folder's own index, closing it first if it is open. The
/// folder stays listed, and the next open builds the index again.
#[tauri::command]
#[specta::specta]
pub async fn explorer_folder_delete_index(
    root: String,
    state: State<'_, ExplorerState>,
) -> Result<(), ApiError> {
    let manager = index_manager(&state)?;
    folders::delete_index(&manager, &root)
        .await
        .map_err(ApiError::from)
}

/// Removes a folder from the list with its own index; with
/// `delete_threads`, its threads too. Returns how many threads were deleted.
#[tauri::command]
#[specta::specta]
pub async fn explorer_folder_remove(
    root: String,
    delete_threads: bool,
    state: State<'_, ExplorerState>,
) -> Result<u32, ApiError> {
    let manager = index_manager(&state)?;
    let deleted = folders::remove(
        &state.database,
        state.folder_threads(),
        &manager,
        &root,
        delete_threads,
    )
    .await
    .map_err(ApiError::from)?;
    Ok(u32::try_from(deleted).unwrap_or(u32::MAX))
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("explorer")
        .setup(|app, _api| {
            let state = app.state::<ExplorerState>().inner().clone();
            // Registration resumes the builds the last process left running.
            if let Some(manager) = &state.folder_index {
                let window = app.clone();
                manager.on_folder_changed(Arc::new(move |status: &FolderIndexStatusDto| {
                    use tauri::Emitter;
                    if let Err(error) = window.emit(FOLDER_CHANGED_EVENT, status) {
                        tracing::debug!(%error, "Could not publish a folder index update");
                    }
                }));
                tauri::async_runtime::block_on(state.jobs.register_all(vec![manager.job_kind()]));
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            explorer_pick_folder,
            explorer_resolve_root,
            explorer_list_dir,
            explorer_read_file,
            explorer_read_file_bytes,
            explorer_save_file,
            explorer_locate_file,
            explorer_search,
            set_conversation_explorer_root,
            explorer_index_open,
            explorer_index_close,
            explorer_index_status,
            explorer_index_rebuild,
            explorer_folders_list,
            explorer_folder_rename,
            explorer_folder_set_pinned,
            explorer_folder_set_last_thread,
            explorer_folder_set_settings,
            explorer_folder_delete_index,
            explorer_folder_remove
        ])
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sourcework_core::shared::ErrorCode;
    use sourcework_runtime::persistence::Database;

    #[tokio::test]
    async fn explorer_known_scope_rejects_unopened_and_app_data_and_allows_known_folder() {
        let pool = sourcework_runtime::testing::sqlite::migrated_in_memory()
            .await
            .unwrap();
        let db = Database::new(pool);
        let app_data = tempfile::tempdir().unwrap();
        let folder = tempfile::tempdir().unwrap();
        let payload = b"\x89PNG\r\n\x1a\nhello-preview";
        std::fs::write(folder.path().join("diagram.png"), payload).unwrap();
        let root = folder.path().to_str().unwrap().to_owned();

        // Unopened folder must be refused even when files exist inside it.
        let err =
            open_known_explorer_scope_for_db(&db, app_data.path().to_path_buf(), root.clone())
                .await
                .unwrap_err();
        assert_eq!(err.code, ErrorCode::PermissionDenied);

        // Recording app_data_dir directly in DB must still be refused by sensitive-root confinement.
        let app_root = app_data.path().to_str().unwrap().to_owned();
        let app_scope = Scope::open(&app_root).unwrap();
        folders::record_open(&db, &app_scope.root_string())
            .await
            .unwrap();
        let sec_err =
            open_known_explorer_scope_for_db(&db, app_data.path().to_path_buf(), app_root)
                .await
                .unwrap_err();
        assert_eq!(sec_err.code, ErrorCode::SecurityViolation);

        // Once recorded in explorer_folders, opening the scope and reading bytes succeed.
        let scope = Scope::open(&root).unwrap();
        folders::record_open(&db, &scope.root_string())
            .await
            .unwrap();
        let authorized = open_known_explorer_scope_for_db(&db, app_data.path().to_path_buf(), root)
            .await
            .unwrap();
        let bytes = blocking(move || fs::read_file_bytes(&authorized, "diagram.png"))
            .await
            .unwrap();
        assert_eq!(bytes, payload);
    }
}
