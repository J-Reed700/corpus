//! Batch plugin: file and URL imports, run as jobs.

use super::dto::{
    BatchJobStatusDto, CancelBatchJobRequestDto, CancelBatchJobResponseDto,
    DeleteBatchJobResponseDto, GetBatchJobStatusRequestDto, ListBatchJobsRequestDto,
    ListBatchJobsResponseDto, RetryFailedItemsResponseDto, StartBatchFileImportRequestDto,
    StartBatchFileImportResponseDto, StartBatchUrlImportRequestDto, StartBatchUrlImportResponseDto,
};
use super::file_job::{EmbeddingLoader, FileImporter};
use super::imports::{BatchImports, FileImport};
use super::repository::BatchItems;
use super::url_job::UrlImporter;
use crate::infrastructure::persistence::repositories::document_scope::SqliteDocumentScope;
use crate::interfaces::di::states::BatchState;
use sourcework_core::shared::{error::AppError, ipc::ApiError};
use std::sync::Arc;
use tauri::{
    plugin::{Builder, TauriPlugin},
    Manager, Runtime, State,
};

fn imports(state: &BatchState) -> BatchImports {
    BatchImports::new(
        state.jobs.clone(),
        state.database.clone(),
        BatchItems::new(state.database.clone()),
        Arc::new(SqliteDocumentScope::new(state.database.clone())),
    )
}

/// An import waits for the embedding model, so starting one without a model
/// that can load is refused up front.
async fn require_embedding(state: &BatchState) -> Result<(), AppError> {
    sourcework_core::application::ports::require_loaded_ready(state.get_or_load_embedding().await)
        .await?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn batch_import_files(
    request: StartBatchFileImportRequestDto,
    state: State<'_, BatchState>,
) -> Result<StartBatchFileImportResponseDto, ApiError> {
    for path in &request.file_paths {
        sourcework_core::shared::fs::confinement::reject_sensitive_path(
            std::path::Path::new(path),
            Some(state.data_dir.as_path()),
        )
        .map_err(ApiError::from)?;
    }
    let started = match require_embedding(&state).await {
        Ok(()) => {
            imports(&state)
                .start_files(FileImport {
                    file_paths: request.file_paths,
                    space_id: request.space_id,
                    owner_conversation_id: request.owner_conversation_id,
                    indexing: request.indexing,
                })
                .await
        }
        Err(error) => Err(error),
    };
    Ok(StartBatchFileImportResponseDto { job_id: started? })
}

#[tauri::command]
#[specta::specta]
pub async fn batch_import_urls(
    request: StartBatchUrlImportRequestDto,
    state: State<'_, BatchState>,
) -> Result<StartBatchUrlImportResponseDto, ApiError> {
    let started = async {
        require_embedding(&state).await?;
        imports(&state)
            .start_urls(&request.urls, request.options)
            .await
    }
    .await;
    Ok(StartBatchUrlImportResponseDto { job_id: started? })
}

#[tauri::command]
#[specta::specta]
pub async fn get_batch_status(
    request: GetBatchJobStatusRequestDto,
    state: State<'_, BatchState>,
) -> Result<BatchJobStatusDto, ApiError> {
    Ok(imports(&state).status(&request.job_id).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_batch(
    request: CancelBatchJobRequestDto,
    state: State<'_, BatchState>,
) -> Result<CancelBatchJobResponseDto, ApiError> {
    let cancelled = imports(&state).cancel(&request.job_id).await;
    Ok(CancelBatchJobResponseDto {
        cancelled_count: cancelled?,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn get_batch_history(
    request: ListBatchJobsRequestDto,
    state: State<'_, BatchState>,
) -> Result<ListBatchJobsResponseDto, ApiError> {
    Ok(ListBatchJobsResponseDto {
        jobs: imports(&state).list(request.limit, request.offset).await?,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn delete_batch_job(
    job_id: String,
    state: State<'_, BatchState>,
) -> Result<DeleteBatchJobResponseDto, ApiError> {
    imports(&state).delete(&job_id).await?;
    Ok(DeleteBatchJobResponseDto { success: true })
}

/// Retries an import's failed items as a new attempt that takes over its
/// items; `item_id` retries one, optionally from `replacement_path`.
#[tauri::command]
#[specta::specta]
pub async fn retry_failed_items(
    job_id: String,
    item_id: Option<String>,
    replacement_path: Option<String>,
    state: State<'_, BatchState>,
) -> Result<RetryFailedItemsResponseDto, ApiError> {
    if let Some(ref path) = replacement_path {
        sourcework_core::shared::fs::confinement::reject_sensitive_path(
            std::path::Path::new(path),
            Some(state.data_dir.as_path()),
        )
        .map_err(ApiError::from)?;
    }
    let (new_job_id, retried_count) = imports(&state)
        .retry(&job_id, item_id.as_deref(), replacement_path.as_deref())
        .await?;
    Ok(RetryFailedItemsResponseDto {
        new_job_id,
        retried_count,
    })
}

fn embedding_loader(state: &BatchState) -> EmbeddingLoader {
    let state = state.clone();
    Arc::new(move || {
        let state = state.clone();
        Box::pin(async move { state.get_or_load_embedding().await })
    })
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("batch")
        .setup(|app, _api| {
            let state = app.state::<BatchState>().inner().clone();
            let files = FileImporter {
                index_file: Arc::clone(&state.index_file_use_case),
                document_scope: Arc::new(SqliteDocumentScope::new(state.database.clone())),
                load_embedding: embedding_loader(&state),
            };
            let urls = UrlImporter {
                ingest: Arc::clone(&state.ingest_web_url_use_case),
                load_embedding: embedding_loader(&state),
            };
            // Registration settles imports the last process left running,
            // then resumes them from their pending items.
            tauri::async_runtime::block_on(state.jobs.register_all(super::worker::job_kinds(
                &BatchItems::new(state.database.clone()),
                files,
                urls,
            )));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            batch_import_files,
            batch_import_urls,
            get_batch_status,
            cancel_batch,
            get_batch_history,
            delete_batch_job,
            retry_failed_items,
        ])
        .build()
}
