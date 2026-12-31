use super::*;

#[tauri::command]
#[specta::specta]
pub async fn create_learning_tangent(
    request: CreateLearningTangentRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningTangentDto, ApiError> {
    LearningRepository::new(state.database().clone())
        .create_tangent(&request)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn list_learning_tangents(
    request: ListLearningTangentsRequestDto,
    state: State<'_, LearningState>,
) -> Result<Vec<LearningTangentDto>, ApiError> {
    LearningRepository::new(state.database().clone())
        .list_tangents(request.program_id.as_deref())
        .await
        .map_err(ApiError::from)
}
