use super::*;

#[tauri::command]
#[specta::specta]
pub async fn get_learning_recall_workspace(
    program_id: String,
    state: State<'_, LearningState>,
) -> Result<LearningRecallWorkspaceDto, ApiError> {
    crate::features::learning::recall_repository::LearningRecallRepository::new(
        state.database().clone(),
    )
    .workspace(&program_id)
    .await
    .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn save_learning_recall_card(
    request: SaveLearningRecallCardRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningRecallWorkspaceDto, ApiError> {
    crate::features::learning::recall_repository::LearningRecallRepository::new(
        state.database().clone(),
    )
    .save_card(&request)
    .await
    .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn decide_learning_recall_duplicate(
    request: DecideLearningRecallDuplicateRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningRecallWorkspaceDto, ApiError> {
    crate::features::learning::recall_repository::LearningRecallRepository::new(
        state.database().clone(),
    )
    .decide_duplicate(&request)
    .await
    .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn review_learning_recall_card(
    request: ReviewLearningRecallCardRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningRecallWorkspaceDto, ApiError> {
    crate::features::learning::recall_repository::LearningRecallRepository::new(
        state.database().clone(),
    )
    .review_card(&request)
    .await
    .map_err(ApiError::from)
}
