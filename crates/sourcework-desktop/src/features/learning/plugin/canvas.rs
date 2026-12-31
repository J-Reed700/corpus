use super::*;

#[tauri::command]
#[specta::specta]
pub async fn get_learning_canvas_workspace(
    id: String,
    state: State<'_, LearningState>,
) -> Result<LearningCanvasWorkspaceDto, ApiError> {
    crate::features::learning::canvas_repository::LearningCanvasRepository::new(
        state.database().clone(),
    )
    .workspace(&id)
    .await
    .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn create_learning_canvas(
    request: CreateLearningCanvasRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningCanvasWorkspaceDto, ApiError> {
    let scene = crate::features::learning::canvas_repository::validate_scene(&request.scene_json)
        .map_err(ApiError::from)?;
    let repo = crate::features::learning::canvas_repository::LearningCanvasRepository::new(
        state.database().clone(),
    );
    repo.create(&request, &scene)
        .await
        .map_err(ApiError::from)?;
    repo.workspace(&request.program_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn save_learning_canvas(
    request: SaveLearningCanvasRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningCanvasWorkspaceDto, ApiError> {
    let scene = crate::features::learning::canvas_repository::validate_scene(&request.scene_json)
        .map_err(ApiError::from)?;
    let repo = crate::features::learning::canvas_repository::LearningCanvasRepository::new(
        state.database().clone(),
    );
    repo.save(&request, &scene).await.map_err(ApiError::from)?;
    repo.workspace(&request.program_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn create_learning_canvas_snapshot(
    request: CreateLearningCanvasSnapshotRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningCanvasWorkspaceDto, ApiError> {
    let repo = crate::features::learning::canvas_repository::LearningCanvasRepository::new(
        state.database().clone(),
    );
    repo.create_snapshot(&request)
        .await
        .map_err(ApiError::from)?;
    repo.workspace(&request.program_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn restore_learning_canvas_snapshot(
    request: RestoreLearningCanvasSnapshotRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningCanvasWorkspaceDto, ApiError> {
    let repo = crate::features::learning::canvas_repository::LearningCanvasRepository::new(
        state.database().clone(),
    );
    repo.restore(&request).await.map_err(ApiError::from)?;
    repo.workspace(&request.program_id)
        .await
        .map_err(ApiError::from)
}
