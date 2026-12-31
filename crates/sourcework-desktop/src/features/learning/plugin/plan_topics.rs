use super::*;
use crate::features::learning::course_plan::{
    self, ChangeCoursePlanEntriesRequestDto, CoursePlanViewDto, EditCoursePlanEntryRequestDto,
    PlanLearningCourseRequestDto, UndoCoursePlanEntryRequestDto,
};

#[tauri::command]
#[specta::specta]
pub async fn get_learning_course_plan(
    program_id: String,
    state: State<'_, LearningState>,
) -> Result<CoursePlanViewDto, ApiError> {
    course_plan::view(state.database(), &program_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn plan_learning_course(
    request: PlanLearningCourseRequestDto,
    state: State<'_, LearningState>,
) -> Result<CoursePlanViewDto, ApiError> {
    if let Some(id) = course_plan::queue(state.database(), &request.program_id)
        .await
        .map_err(ApiError::from)?
    {
        state.jobs().submitted(&id).await;
    }
    course_plan::view(state.database(), &request.program_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn edit_learning_course_plan_entry(
    request: EditCoursePlanEntryRequestDto,
    state: State<'_, LearningState>,
) -> Result<CoursePlanViewDto, ApiError> {
    course_plan::edit_entry(state.database(), request)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn change_learning_course_plan_entries(
    request: ChangeCoursePlanEntriesRequestDto,
    state: State<'_, LearningState>,
) -> Result<CoursePlanViewDto, ApiError> {
    course_plan::check_change(state.database(), &request)
        .await
        .map_err(ApiError::from)?;
    let pin = learning_model(
        &state,
        model_requirements::course_plan(),
        "Changing the planned topics",
    )
    .await?;
    course_plan::change_entries(state.database(), pin.llm.as_ref(), request)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn undo_learning_course_plan_entry(
    request: UndoCoursePlanEntryRequestDto,
    state: State<'_, LearningState>,
) -> Result<CoursePlanViewDto, ApiError> {
    course_plan::undo_entry(state.database(), request)
        .await
        .map_err(ApiError::from)
}
