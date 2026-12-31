use crate::features::file::dto::{
    FileMetadataDto, GetFileMetadataRequestDto, GetFilePathByIdRequestDto, OpenFileByIdRequestDto,
    OpenFileRequestDto, OpenFileResponseDto, ReadFileBytesRequestDto, ReadFileContentRequestDto,
    ShowInFolderRequestDto,
};
use crate::interfaces::di::states::FileState;
use sourcework_core::shared::error::AppError;
use sourcework_core::shared::ipc::ApiError;
use tauri::State;

use sourcework_core::application::contracts::file_library::{IndexedFolder, IndexingActivity};

/// Core implementation - Opens a file in the system's default application or returns internal rendering info
///
/// Opens the specified file using the operating system's default application for that file type.
/// For web articles (detected by article.md + page.html), returns internal rendering info instead.
/// Uses platform-specific APIs to prevent command injection vulnerabilities.
///
/// # Security
///
/// - **Path Validation (CWE-22)**: Validates path to prevent directory traversal attacks
/// - **Command Injection Prevention (CWE-78)**: Uses `opener` crate with platform-specific APIs that don't invoke shell
pub async fn open_file_impl(
    state: &FileState,
    path: String,
) -> Result<OpenFileResponseDto, AppError> {
    let request = OpenFileRequestDto { path };
    state.open_file_use_case.execute(request).await
}

/// Legacy Tauri shim - Opens a file in the system's default application or returns internal rendering info
///
/// Opens the specified file using the operating system's default application for that file type.
/// For web articles (detected by article.md + page.html), returns internal rendering info instead.
/// Uses platform-specific APIs to prevent command injection vulnerabilities.
#[tauri::command]
#[specta::specta]
pub async fn open_file(
    path: String,
    state: State<'_, FileState>,
) -> Result<OpenFileResponseDto, ApiError> {
    open_file_impl(&state, path).await.map_err(ApiError::from)
}

/// Core implementation - Opens a file by database ID in the system's default application or returns internal rendering info
///
/// Looks up the file path from the database using the document ID, then either opens it in the
/// system's default application or returns information for internal rendering (for web articles).
///
/// # Security
///
/// - **Path Validation (CWE-22)**: Resolves and validates full path before opening
/// - **Command Injection Prevention (CWE-78)**: Uses `opener` crate with safe platform APIs
pub async fn open_file_by_id_impl(
    state: &FileState,
    file_id: String,
) -> Result<OpenFileResponseDto, AppError> {
    let request = OpenFileByIdRequestDto {
        document_id: file_id,
    };
    state.open_file_by_id_use_case.execute(request).await
}

/// Legacy Tauri shim - Opens a file by database ID in the system's default application or returns internal rendering info
#[tauri::command]
#[specta::specta]
pub async fn open_file_by_id(
    file_id: String,
    state: State<'_, FileState>,
) -> Result<OpenFileResponseDto, ApiError> {
    open_file_by_id_impl(&state, file_id)
        .await
        .map_err(ApiError::from)
}

/// Retrieves the absolute file path for a file by its database ID
///
/// Queries the database for the file path using document ID. Useful for displaying
/// file locations or performing file operations that require the full path.
///
/// # Errors
///
/// * `AppError::Other` - Database query failed
/// * `Err(String)` - Document ID not found in database (converted from `ok_or_else`)
/// * `AppError::Other` - File exists in database but not on disk
///
/// # Security
///
/// - **TOCTOU Prevention**: Validates file exists on disk before returning path
pub async fn get_file_path_by_id(
    file_id: String,
    state: State<'_, FileState>,
) -> Result<String, AppError> {
    let request = GetFilePathByIdRequestDto {
        document_id: file_id,
    };
    let response = state.get_file_path_by_id_use_case.execute(request).await?;

    if response.exists {
        Ok(response.path)
    } else {
        Err(AppError::NotFound(format!(
            "File not found on disk: {}",
            response.path
        )))
    }
}

/// The watched folders, each with how many documents its files became.
pub async fn get_indexed_folders(
    state: State<'_, FileState>,
) -> Result<Vec<IndexedFolder>, AppError> {
    state.file_library.indexed_folders().await
}

/// The ids of the documents that files in the watched folder `path` became.
pub async fn get_folder_documents(
    state: State<'_, FileState>,
    path: String,
) -> Result<Vec<String>, AppError> {
    state.file_library.folder_documents(&path).await
}

/// Retrieves recent indexing activities with configurable limit
///
/// Returns the most recent indexing activities (document indexing operations) ordered
/// by timestamp. Useful for displaying indexing history or monitoring indexing progress.
///
/// # Errors
///
/// * `AppError::Other` - Failed to fetch indexing activities from database
///
/// # Security
///
/// - **Limit**: At most `limit` activities, which must be at least 1
/// - **SQL Injection Prevention**: Uses parameterized queries with bind
pub async fn get_indexing_activities(
    state: State<'_, FileState>,
    limit: usize,
) -> Result<Vec<IndexingActivity>, AppError> {
    state.file_library.indexing_activities(limit).await
}

/// Core implementation - Reads the content of a file for preview purposes
///
/// # Security
/// - Path validation prevents directory traversal (CWE-22)
/// - Admitted against measured available system memory to prevent WebView/IPC OOM (CWE-770)
pub async fn read_file_content_impl(state: &FileState, path: String) -> Result<String, AppError> {
    let request = ReadFileContentRequestDto { path };
    Ok(state
        .read_file_content_use_case
        .execute(request)
        .await?
        .content)
}

/// Core implementation - Reads the content of a file as bytes for preview purposes
///
/// # Security
/// - Path validation prevents directory traversal (CWE-22)
/// - Admitted against measured available system memory to prevent WebView/IPC OOM (CWE-770)
pub async fn read_file_bytes_impl(state: &FileState, path: String) -> Result<Vec<u8>, AppError> {
    let request = ReadFileBytesRequestDto { path };
    state.read_file_bytes_use_case.execute(request).await
}

/// Legacy Tauri shim - Reads the content of a file for preview purposes
#[tauri::command]
#[specta::specta]
pub async fn read_file_content(
    path: String,
    state: State<'_, FileState>,
) -> Result<String, ApiError> {
    read_file_content_impl(&state, path)
        .await
        .map_err(ApiError::from)
}

/// Binary Tauri IPC response (raw bytes without JSON number-array encoding)
/// typed as `ArrayBuffer` in generated TypeScript bindings.
pub struct BinaryIpcResponse(tauri::ipc::Response);

impl BinaryIpcResponse {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(tauri::ipc::Response::new(bytes))
    }
}

impl tauri::ipc::IpcResponse for BinaryIpcResponse {
    fn body(self) -> tauri::Result<tauri::ipc::InvokeResponseBody> {
        self.0.body()
    }
}

impl specta::Type for BinaryIpcResponse {
    fn inline(_type_map: &mut specta::TypeMap, _generics: specta::Generics) -> specta::DataType {
        specta::datatype::GenericType::from(std::borrow::Cow::Borrowed("ArrayBuffer")).into()
    }
}

/// Legacy Tauri shim - Reads the content of a file as raw binary bytes over Tauri IPC.
#[tauri::command]
#[specta::specta]
pub async fn read_file_bytes(
    path: String,
    state: State<'_, FileState>,
) -> Result<BinaryIpcResponse, ApiError> {
    let bytes = read_file_bytes_impl(&state, path)
        .await
        .map_err(ApiError::from)?;
    Ok(BinaryIpcResponse::new(bytes))
}

/// Core implementation - Retrieves file metadata (size and modification time) for a given path
///
/// # Security
///
/// - **Path Validation (CWE-22)**: Validates path to prevent directory traversal attacks
pub async fn get_file_metadata_impl(
    state: &FileState,
    path: String,
) -> Result<FileMetadataDto, AppError> {
    let request = GetFileMetadataRequestDto { path };
    state.get_file_metadata_use_case.execute(request).await
}

/// Core implementation - Reveals a file in the system file explorer
///
/// # Security
///
/// - **Path Validation (CWE-22)**: Validates path to prevent directory traversal attacks
/// - **Command Injection Prevention (CWE-78)**: Uses defense-in-depth approach with platform-specific safety
pub async fn show_in_folder_impl(state: &FileState, path: String) -> Result<(), AppError> {
    let request = ShowInFolderRequestDto { path };
    state.show_in_folder_use_case.execute(request).await?;
    Ok(())
}

/// Legacy Tauri shim - Reveals a file in the system file explorer
#[tauri::command]
#[specta::specta]
pub async fn show_in_folder(path: String, state: State<'_, FileState>) -> Result<(), ApiError> {
    show_in_folder_impl(&state, path)
        .await
        .map_err(ApiError::from)
}

#[cfg(test)]
mod tests;
