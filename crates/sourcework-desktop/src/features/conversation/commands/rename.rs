//! Renaming a conversation.

use crate::interfaces::di::states::ConversationState;
use sourcework_core::shared::error::Result;
use tauri::State;

/// Renames a conversation; the new title is validated and sanitized.
///
/// # Errors
///
/// * `AppError::InvalidInput` - Title validation failed (empty, too long, or XSS detected)
/// * `AppError::NotFound` - Conversation ID not found
/// * `AppError::Other` - Database update failed
pub async fn rename_conversation_impl(
    state: &ConversationState,
    conversation_id: String,
    new_title: String,
) -> Result<()> {
    let sanitized_title = super::conversation_title(&state.security_context, &new_title)?;
    state
        .conversation_service
        .rename_conversation(&conversation_id, sanitized_title)
        .await?;

    Ok(())
}

/// Tauri command wrapper
#[tracing::instrument(skip(state), fields(conversation_id = %conversation_id, new_title = %new_title))]
pub async fn rename_conversation(
    state: State<'_, ConversationState>,
    conversation_id: String,
    new_title: String,
) -> Result<()> {
    rename_conversation_impl(state.inner(), conversation_id, new_title).await
}
