use super::*;
use crate::features::learning::recall::{
    study_dto::*, study_repository::StudyRepository, study_service as service,
};

#[tauri::command]
#[specta::specta]
pub async fn list_study_decks(
    state: State<'_, LearningState>,
) -> Result<Vec<StudyDeckSummaryDto>, ApiError> {
    StudyRepository::new(state.database().clone())
        .list(chrono::Utc::now().timestamp_millis())
        .await
        .map_err(ApiError::from)
}
#[tauri::command]
#[specta::specta]
pub async fn get_study_deck(
    id: String,
    state: State<'_, LearningState>,
) -> Result<StudyDeckDto, ApiError> {
    StudyRepository::new(state.database().clone())
        .get(&id)
        .await
        .map_err(ApiError::from)
}
#[tauri::command]
#[specta::specta]
pub async fn generate_study_deck(
    request: GenerateStudyDeckRequestDto,
    state: State<'_, LearningState>,
) -> Result<StudyDeckDto, ApiError> {
    service::validate_generation(&request).map_err(ApiError::from)?;
    let pin = learning_model(
        &state,
        model_requirements::study_deck(request.count),
        &format!("A {}-card study deck", request.count),
    )
    .await?;
    let llm = &pin.llm;
    service::generate_deck(
        &StudyRepository::new(state.database().clone()),
        state.library_passages().as_ref(),
        llm.as_ref(),
        request,
    )
    .await
    .map_err(ApiError::from)
}
#[tauri::command]
#[specta::specta]
pub async fn generate_conversation_study_deck(
    request: GenerateConversationStudyDeckRequestDto,
    state: State<'_, LearningState>,
) -> Result<StudyDeckDto, ApiError> {
    let pin = learning_model(
        &state,
        model_requirements::conversation_study_deck(),
        "This study deck",
    )
    .await?;
    let llm = &pin.llm;
    service::generate_conversation_deck(
        &StudyRepository::new(state.database().clone()),
        llm.as_ref(),
        request,
    )
    .await
    .map_err(ApiError::from)
}
#[tauri::command]
#[specta::specta]
pub async fn review_study_card(
    request: ReviewStudyCardRequestDto,
    state: State<'_, LearningState>,
) -> Result<StudyCardDto, ApiError> {
    service::review(&StudyRepository::new(state.database().clone()), request)
        .await
        .map_err(ApiError::from)
}
#[tauri::command]
#[specta::specta]
pub async fn delete_study_deck(
    id: String,
    state: State<'_, LearningState>,
) -> Result<(), ApiError> {
    StudyRepository::new(state.database().clone())
        .delete_deck(&id)
        .await
        .map_err(ApiError::from)
}
#[tauri::command]
#[specta::specta]
pub async fn set_study_deck_target(
    request: SetStudyDeckTargetRequestDto,
    state: State<'_, LearningState>,
) -> Result<StudyDeckDto, ApiError> {
    service::set_target(&StudyRepository::new(state.database().clone()), request)
        .await
        .map_err(ApiError::from)
}
#[tauri::command]
#[specta::specta]
pub async fn create_interview_study_deck(
    request: CreateInterviewStudyDeckRequestDto,
    state: State<'_, LearningState>,
) -> Result<StudyDeckDto, ApiError> {
    let database = state.database().clone();
    service::create_interview_deck(&StudyRepository::new(database.clone()), &database, request)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn create_study_deck(
    request: CreateStudyDeckRequestDto,
    state: State<'_, LearningState>,
) -> Result<StudyDeckDto, ApiError> {
    service::create_deck(&StudyRepository::new(state.database().clone()), request)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn add_study_card(
    request: AddStudyCardRequestDto,
    state: State<'_, LearningState>,
) -> Result<StudyCardDto, ApiError> {
    service::add_card(&StudyRepository::new(state.database().clone()), request)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn delete_study_card(
    id: String,
    state: State<'_, LearningState>,
) -> Result<(), ApiError> {
    service::delete_card(&StudyRepository::new(state.database().clone()), &id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn set_study_card_format(
    request: SetStudyCardFormatRequestDto,
    state: State<'_, LearningState>,
) -> Result<StudyCardDto, ApiError> {
    service::set_card_format(&StudyRepository::new(state.database().clone()), request)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn set_study_card_suspended(
    request: SetStudyCardSuspendedRequestDto,
    state: State<'_, LearningState>,
) -> Result<StudyCardDto, ApiError> {
    service::set_card_suspended(&StudyRepository::new(state.database().clone()), request)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn reset_study_card_progress(
    id: String,
    state: State<'_, LearningState>,
) -> Result<StudyCardDto, ApiError> {
    service::reset_card_progress(&StudyRepository::new(state.database().clone()), &id)
        .await
        .map_err(ApiError::from)
}
