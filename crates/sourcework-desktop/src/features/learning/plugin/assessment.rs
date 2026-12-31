use super::*;

// Quizzes and tests (docs/design/2026-10-23-quizzes-and-tests.md, section 6.3).

pub(super) fn assessment_repo(
    state: &LearningState,
) -> crate::features::learning::assessment_repository::LearningAssessmentRepository {
    crate::features::learning::assessment_repository::LearningAssessmentRepository::new(
        state.database().clone(),
    )
}

#[tauri::command]
#[specta::specta]
pub async fn get_learning_quiz_overview(
    program_id: String,
    state: State<'_, LearningState>,
) -> Result<LearningQuizOverviewDto, ApiError> {
    assessment_repo(&state)
        .overview(&program_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn update_learning_quiz_settings(
    request: UpdateLearningQuizSettingsRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningQuizOverviewDto, ApiError> {
    let hash = source_request_hash(&request).map_err(ApiError::from)?;
    let repo = assessment_repo(&state);
    repo.update_settings(&request, &hash)
        .await
        .map_err(ApiError::from)?;
    repo.overview(&request.program_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn prepare_learning_quiz_bank(
    request: PrepareLearningQuizBankRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningGenerationJob, ApiError> {
    let id = crate::features::learning::quiz_bank_jobs::queue_bank(
        state.database(),
        &request.operation_id,
        &request.program_id,
        &request.scope,
        request.top_up,
    )
    .await
    .map_err(ApiError::from)?;
    state.jobs().submitted(&id).await;
    crate::features::learning::curriculum_repository::LearningCurriculumRepository::new(
        state.database().clone(),
    )
    .job(&id)
    .await
    .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn start_learning_quiz(
    request: StartLearningQuizRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningAssessmentFormDto, ApiError> {
    let hash = source_request_hash(&request).map_err(ApiError::from)?;
    assessment_repo(&state)
        .start_quiz(&request, &hash)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn get_learning_assessment_form(
    id: String,
    state: State<'_, LearningState>,
) -> Result<LearningAssessmentFormDto, ApiError> {
    assessment_repo(&state)
        .get_form(&id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn save_learning_assessment_response(
    request: SaveLearningAssessmentResponseRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningAssessmentFormDto, ApiError> {
    let hash = source_request_hash(&request).map_err(ApiError::from)?;
    assessment_repo(&state)
        .save_response(&request, &hash)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn interrupt_learning_assessment_form(
    request: MutateLearningAssessmentFormRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningAssessmentFormDto, ApiError> {
    let hash = source_request_hash(&request).map_err(ApiError::from)?;
    assessment_repo(&state)
        .interrupt(&request, &hash)
        .await
        .map_err(ApiError::from)
}

/// Keyed answers are graded at once; written answers and short-answer
/// near-misses go to the grading job, which this starts.
#[tauri::command]
#[specta::specta]
pub async fn submit_learning_assessment_form(
    request: MutateLearningAssessmentFormRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningAssessmentFormDto, ApiError> {
    let hash = source_request_hash(&request).map_err(ApiError::from)?;
    let (form, job) = assessment_repo(&state)
        .submit(&request, &hash)
        .await
        .map_err(ApiError::from)?;
    if let Some(job) = job {
        state.jobs().submitted(&job).await;
    }
    Ok(form)
}

/// Grade the answers still pending after a stopped or failed grading job.
#[tauri::command]
#[specta::specta]
pub async fn resume_learning_quiz_grading(
    request: ResumeLearningQuizGradingRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningAssessmentFormDto, ApiError> {
    let repo = assessment_repo(&state);
    let Some(job) = repo
        .resume_grading(&request)
        .await
        .map_err(ApiError::from)?
    else {
        return repo
            .get_form(&request.form_id)
            .await
            .map_err(ApiError::from);
    };
    state.jobs().submitted(&job).await;
    repo.get_form(&request.form_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn contest_learning_quiz_grade(
    request: ContestLearningQuizGradeRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningAssessmentFormDto, ApiError> {
    let hash = source_request_hash(&request).map_err(ApiError::from)?;
    let (form, job) = assessment_repo(&state)
        .contest(&request, &hash)
        .await
        .map_err(ApiError::from)?;
    if let Some(job) = job {
        state.jobs().submitted(&job).await;
    }
    Ok(form)
}

#[tauri::command]
#[specta::specta]
pub async fn override_learning_quiz_grade(
    request: OverrideLearningQuizGradeRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningAssessmentFormDto, ApiError> {
    let hash = source_request_hash(&request).map_err(ApiError::from)?;
    assessment_repo(&state)
        .override_grade(&request, &hash)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn report_learning_quiz_item(
    request: ReportLearningQuizItemRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningAssessmentFormDto, ApiError> {
    let hash = source_request_hash(&request).map_err(ApiError::from)?;
    assessment_repo(&state)
        .report_item(&request, &hash)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn add_learning_quiz_misses_to_recall(
    request: AddLearningQuizMissesToRecallRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningQuizMissesToRecallDto, ApiError> {
    let hash = source_request_hash(&request).map_err(ApiError::from)?;
    assessment_repo(&state)
        .add_misses_to_recall(&request, &hash)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn accept_learning_follow_up(
    request: DecideLearningFollowUpRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningQuizOverviewDto, ApiError> {
    let hash = source_request_hash(&(&request, true)).map_err(ApiError::from)?;
    let repo = assessment_repo(&state);
    repo.decide_follow_up(&request, true, &hash)
        .await
        .map_err(ApiError::from)?;
    repo.overview(&request.program_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn dismiss_learning_follow_up(
    request: DecideLearningFollowUpRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningQuizOverviewDto, ApiError> {
    let hash = source_request_hash(&(&request, false)).map_err(ApiError::from)?;
    let repo = assessment_repo(&state);
    repo.decide_follow_up(&request, false, &hash)
        .await
        .map_err(ApiError::from)?;
    repo.overview(&request.program_id)
        .await
        .map_err(ApiError::from)
}

/// The job workers for quiz banks and grading, with the Learning model.
pub(super) fn quiz_workers(
    state: &LearningState,
) -> (
    crate::features::learning::quiz_bank_jobs::QuizBankWorker,
    crate::features::learning::quiz_bank_jobs::QuizGradingWorker,
) {
    let loader =
        |state: LearningState,
         requirements: sourcework_core::application::ports::llm_port::ModelRequirements|
         -> crate::features::learning::quiz_bank_jobs::ModelLoader {
            std::sync::Arc::new(move || {
                let state = state.clone();
                let requirements = requirements.clone();
                Box::pin(async move { state.learning_llm(requirements).await })
            })
        };
    (
        crate::features::learning::quiz_bank_jobs::QuizBankWorker {
            database: state.database().clone(),
            edits: std::sync::Arc::clone(state.content_edits()),
            load_llm: loader(state.clone(), model_requirements::assessment()),
        },
        crate::features::learning::quiz_bank_jobs::QuizGradingWorker {
            database: state.database().clone(),
            load_llm: loader(state.clone(), model_requirements::assessment()),
        },
    )
}
