use super::*;

pub(super) async fn learning_memory(
    state: &LearningState,
    program_id: &str,
) -> sourcework_core::shared::error::Result<LearningMemoryDto> {
    let repo = LearningRepository::new(state.database().clone());
    let memory = repo.memory_state(program_id).await?;
    let mut lesson_notes = Vec::with_capacity(memory.lesson_notes.len());
    for (lesson_id, note_id) in memory.lesson_notes {
        let note = state.workspace_note(&note_id).await?;
        lesson_notes.push(LearningLessonNoteDto { lesson_id, note });
    }
    let now = chrono::Utc::now().timestamp_millis();
    let (study_deck, due_count) = match memory.deck_id.as_deref() {
        Some(deck_id) => {
            let deck = crate::features::learning::recall::study_repository::StudyRepository::new(
                state.database().clone(),
            )
            .get(deck_id)
            .await?;
            let due = deck
                .cards
                .iter()
                .filter(|card| !card.suspended && card.due_at <= now)
                .count() as i64;
            (Some(deck), due)
        }
        None => (None, 0),
    };
    Ok(LearningMemoryDto {
        program_id: program_id.into(),
        journal_id: memory.journal_id,
        lesson_notes,
        study_deck,
        drafts: memory.drafts,
        accepted_cards: memory.accepted_cards,
        due_count,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn get_learning_memory(
    id: String,
    state: State<'_, LearningState>,
) -> Result<LearningMemoryDto, ApiError> {
    learning_memory(&state, &id).await.map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn ensure_learning_lesson_note(
    request: EnsureLearningLessonNoteRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningMemoryDto, ApiError> {
    let repo = LearningRepository::new(state.database().clone());
    let program = repo
        .get(&request.program_id)
        .await
        .map_err(ApiError::from)?;
    let lesson = program
        .modules
        .iter()
        .flat_map(|m| &m.lessons)
        .find(|l| l.id == request.lesson_id)
        .ok_or_else(|| {
            ApiError::from(sourcework_core::shared::error::AppError::NotFound(
                "Lesson does not belong to this learning program.".into(),
            ))
        })?;
    let (title, content) =
        crate::features::learning::repository::lesson_note_draft(&program, lesson);
    let (note_id, created) = repo
        .ensure_lesson_note(&request.program_id, &request.lesson_id, &title, &content)
        .await
        .map_err(ApiError::from)?;
    if created {
        state.sync_workspace_notes_to_vault();
    }
    let _ = note_id;
    learning_memory(&state, &request.program_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn generate_learning_card_drafts(
    request: GenerateLearningCardDraftsRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningMemoryDto, ApiError> {
    let repo = LearningRepository::new(state.database().clone());
    let mut program = repo
        .get(&request.program_id)
        .await
        .map_err(ApiError::from)?;
    // The program's sources carry stored previews; the model reads the whole
    // captured text of each cited version.
    let texts = crate::features::learning::source_library::LearningSourceLibraryRepository::new(
        state.database().clone(),
    )
    .version_texts(&request.program_id)
    .await
    .map_err(ApiError::from)?;
    for source in &mut program.sources {
        if let Some(text) = texts.get(&source.id) {
            source.excerpt.clone_from(text);
        }
    }
    let pin = learning_model(
        &state,
        model_requirements::recall_drafts(request.count),
        "Drafting recall cards",
    )
    .await?;
    let llm = &pin.llm;
    let drafts = crate::features::learning::generation::generate_recall_drafts(
        llm.as_ref(),
        &program,
        &request.lesson_id,
        request.count,
    )
    .await
    .map_err(ApiError::from)?;
    repo.save_generated_drafts(&request.program_id, &request.lesson_id, &drafts)
        .await
        .map_err(ApiError::from)?;
    learning_memory(&state, &request.program_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn save_learning_card_draft(
    request: SaveLearningCardDraftRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningMemoryDto, ApiError> {
    for (value, name) in [
        (&request.question, "Question"),
        (&request.answer, "Answer"),
        (&request.explanation, "Explanation"),
    ] {
        if value.trim().is_empty() {
            return Err(ApiError::from(
                sourcework_core::shared::error::AppError::InvalidInput(format!(
                    "{name} must not be empty."
                )),
            ));
        }
    }
    let repo = LearningRepository::new(state.database().clone());
    repo.save_manual_draft(&request)
        .await
        .map_err(ApiError::from)?;
    learning_memory(&state, &request.program_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn accept_learning_card_draft(
    request: LearningCardDraftActionRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningMemoryDto, ApiError> {
    LearningRepository::new(state.database().clone())
        .accept_card_draft(&request.program_id, &request.draft_id)
        .await
        .map_err(ApiError::from)?;
    learning_memory(&state, &request.program_id)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn discard_learning_card_draft(
    request: LearningCardDraftActionRequestDto,
    state: State<'_, LearningState>,
) -> Result<LearningMemoryDto, ApiError> {
    LearningRepository::new(state.database().clone())
        .discard_card_draft(&request.program_id, &request.draft_id)
        .await
        .map_err(ApiError::from)?;
    learning_memory(&state, &request.program_id)
        .await
        .map_err(ApiError::from)
}
