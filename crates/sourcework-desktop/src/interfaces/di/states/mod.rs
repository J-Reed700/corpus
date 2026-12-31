//! Narrow per-feature Tauri `State` registration.
//!
//! Instead of injecting the monolithic [`Container`] into 600+ Tauri commands
//! as a service locator, bootstrap registers one narrow state struct per
//! feature via [`manage_feature_states`]. Each state holds ONLY the concrete
//! and port handles that feature's commands actually use — never a `Container`.

mod ai_domains;
mod core_domains;
mod workspace_domains;

pub use ai_domains::{ConversationState, LearningState, ModelManagementState};
pub use core_domains::{
    ActivityState, BackupState, BatchState, CacheState, CompareState, CorpusState,
    DownloadPluginState, EditsState, ExtractionState, FavoritesState, FileState,
    FunctionCallingState, HealthState, HuggingFaceState, JobsState, LlmState, MentionsState,
    MetricsState, QaState, RecentState, ReferencesState, SettingsState, SpeechState, TagsState,
    TranscriptionState, UpdatesState, VaultState,
};
pub use workspace_domains::{
    CloudModelsState, DailyNotesState, DocumentListState, ExplorerState, GitReviewState, HubState,
    IndexingCommandState, MemoryState, ModelSetupState, SearchState, TutorChatState, WebState,
};

use tauri::Manager;

use crate::features::corpus_shape::commands::CorpusShapeState;
use crate::interfaces::di::Container;

/// Register every narrow per-feature Tauri `State` handle on `app` from the
/// bootstrap [`Container`].
pub fn manage_feature_states(app: &tauri::AppHandle, container: &Container) {
    // Leaf / system / utility feature states
    app.manage(ActivityState::from_container(container));
    app.manage(BackupState::from_container(container));
    app.manage(BatchState::from_container(container));
    app.manage(CacheState::from_container(container));
    app.manage(CompareState::from_container(container));
    app.manage(CorpusState::from_container(container));
    app.manage(CorpusShapeState::new(
        container.database().clone(),
        container.document_repository(),
        container.chunk_repository(),
        container.embedding_repository(),
        container.utility_llm_loader(),
    ));
    app.manage(DownloadPluginState::from_container(container));
    app.manage(EditsState::from_container(container));
    app.manage(ExtractionState::from_container(container));
    app.manage(FavoritesState::from_container(container));
    app.manage(FileState::from_container(container));
    app.manage(FunctionCallingState::from_container(container));
    app.manage(HealthState::from_container(container));
    app.manage(HuggingFaceState::from_container(container));
    app.manage(JobsState::from_container(container));
    app.manage(LlmState::from_container(container));
    app.manage(MentionsState::from_container(container));
    app.manage(MetricsState::from_container(container));
    app.manage(QaState::from_container(container));
    app.manage(RecentState::from_container(container));
    app.manage(ReferencesState::from_container(container));
    app.manage(SettingsState::from_container(container));
    app.manage(SpeechState::from_container(container));
    app.manage(TagsState::from_container(container));
    app.manage(TranscriptionState::from_container(container));
    app.manage(UpdatesState::from_container(container));
    app.manage(VaultState::from_container(container));

    // Workspace, search, indexing, hub, review, explorer, daily notes, memory, web & shared commands
    app.manage(DailyNotesState::from_container(container));
    app.manage(ExplorerState::from_container(container));
    app.manage(GitReviewState::from_container(container));
    app.manage(HubState::from_container(container));
    app.manage(IndexingCommandState::from_container(container));
    app.manage(MemoryState::from_container(container));
    app.manage(SearchState::from_container(container));
    app.manage(WebState::from_container(container));
    app.manage(CloudModelsState::from_container(container));
    app.manage(DocumentListState::from_container(container));
    app.manage(ModelSetupState::from_container(container));
    app.manage(TutorChatState::from_container(container));

    // AI-heavy domains
    app.manage(ConversationState::from_container(container));
    app.manage(LearningState::from_container(container));
    app.manage(ModelManagementState::from_container(container));
}
