use super::*;

#[tauri::command]
#[specta::specta]
pub async fn deepen_learning_section(
    request: DeepenLearningSectionRequestDto,
    state: State<'_, LearningState>,
) -> Result<DeepenLearningSectionResultDto, ApiError> {
    let pin = learning_model(
        &state,
        model_requirements::section_deep_dive(),
        "Deepening this section",
    )
    .await?;
    let web: std::sync::Arc<dyn WebServiceTrait> = state.web_service();
    crate::features::learning::deepen::deepen_section(
        state.database(),
        pin.llm.as_ref(),
        web,
        &request,
    )
    .await
    .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn critique_lesson_response(
    request: CritiqueLessonResponseRequestDto,
    state: State<'_, LearningState>,
) -> Result<LessonResponseCritiqueDto, ApiError> {
    let pin = learning_model(
        &state,
        model_requirements::lesson_critique(),
        "Checking your reasoning",
    )
    .await?;
    crate::features::learning::critique::critique_response(
        state.database(),
        pin.llm.as_ref(),
        &request,
    )
    .await
    .map_err(ApiError::from)
}
