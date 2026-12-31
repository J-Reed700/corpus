use super::*;

#[tauri::command]
#[specta::specta]
pub async fn get_learning_plan(
    id: String,
    state: State<'_, LearningState>,
) -> Result<LearningPlanDto, ApiError> {
    crate::features::learning::curriculum_repository::LearningCurriculumRepository::new(
        state.database().clone(),
    )
    .plan(&id)
    .await
    .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn preview_learning_curriculum_revision(
    request: PreviewLearningCurriculumRevisionRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningPlanDto, ApiError> {
    crate::features::learning::curriculum_repository::LearningCurriculumRepository::new(
        state.database().clone(),
    )
    .preview(&request)
    .await
    .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn accept_learning_curriculum_revision(
    request: LearningCurriculumRevisionActionRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningPlanDto, ApiError> {
    crate::features::learning::curriculum_repository::LearningCurriculumRepository::new(
        state.database().clone(),
    )
    .accept_revision(&request)
    .await
    .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn discard_learning_curriculum_revision(
    request: DiscardLearningCurriculumRevisionRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningPlanDto, ApiError> {
    crate::features::learning::curriculum_repository::LearningCurriculumRepository::new(
        state.database().clone(),
    )
    .discard_revision(&request)
    .await
    .map_err(ApiError::from)
}
