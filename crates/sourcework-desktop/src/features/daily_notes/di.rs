//! Daily notes feature dependency injection.

use crate::infrastructure::persistence::repositories::workspace_notes::DailyNotesRepository;
use crate::interfaces::di::states::DailyNotesState;
use crate::interfaces::di::Container;
use sourcework_core::application::contracts::notes::WorkspaceNoteDto;
use sourcework_core::shared::error::Result;

/// Daily notes' registrar surface on `Container`.
impl Container {
    /// One journal page as the UI shows it, with the web citations its linked
    /// conversations archived. A feature that keeps notes in the journal reads
    /// them back through this.
    pub async fn workspace_note(&self, note_id: &str) -> Result<WorkspaceNoteDto> {
        let state = DailyNotesState::from_container(self);
        let repository = DailyNotesRepository::new(state.database.clone());
        super::commands::get_note_by_id(&state, &repository, note_id).await
    }
}
