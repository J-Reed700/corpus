//! Compare Plugin — comparison tables across documents.

use crate::features::compare::commands as compare;
use std::sync::Arc;

use crate::features::compare::di::{CompareDeps, LlmLoader};
use crate::features::compare::dto::{CompareDocumentsRequestDto, CompareTableDto};
use crate::features::compare::scoped_search::HybridScopedSearch;
use crate::interfaces::di::states::CompareState;
use sourcework_core::shared::ipc::ApiError;
use tauri::{
    plugin::{Builder, TauriPlugin},
    Manager, Runtime, State,
};

#[tauri::command]
#[specta::specta]
pub async fn compare_documents(
    request: CompareDocumentsRequestDto,
    run_id: String,
    state: State<'_, CompareState>,
    load_llm: State<'_, LlmLoader>,
) -> Result<CompareTableDto, ApiError> {
    let (cancel, _guard) = state.begin_run(run_id);
    let deps = CompareDeps {
        documents: Arc::clone(&state.document_repository),
        search: Arc::new(HybridScopedSearch::new(Arc::clone(
            &state.hybrid_search_use_case,
        ))),
        chunks: Arc::clone(&state.chunk_repository),
        load_llm: load_llm.inner().clone(),
    };
    compare::compare_documents_with_cancel(&deps, request, cancel)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_compare_documents(
    run_id: String,
    state: State<'_, CompareState>,
) -> Result<bool, ApiError> {
    Ok(state.cancel_run(&run_id))
}

/// Bind the chat model behind a loader so the pipeline never sees the state
/// handle. Built once at plugin setup: each load shares one `CompareState` and
/// resolves the model through it at call time, so the loader never holds a
/// stale model.
fn build_llm_loader(state: CompareState) -> LlmLoader {
    let state = Arc::new(state);
    LlmLoader::new(move || {
        let state = Arc::clone(&state);
        Box::pin(async move { state.default_chat_llm().await })
    })
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("compare")
        .setup(|app, _api| {
            let state = app.state::<CompareState>().inner().clone();
            app.manage(build_llm_loader(state));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            compare_documents,
            cancel_compare_documents,
        ])
        .build()
}
