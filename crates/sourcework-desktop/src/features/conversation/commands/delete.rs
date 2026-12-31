//! Deleting a conversation.

use crate::features::conversation::chat::ports::ChatRuntime;
use crate::interfaces::di::states::ConversationState;
use sourcework_core::shared::error::Result;
use tauri::State;

/// Permanently deletes a conversation and all its messages.
///
/// # Errors
///
/// * `AppError::NotFound` - Conversation ID not found, including on a second delete
/// * `AppError::Other` - Database deletion failed
pub async fn delete_conversation_impl(
    runtime: &dyn ChatRuntime,
    conversation_id: String,
) -> Result<()> {
    runtime.delete_conversation(&conversation_id).await
}

/// Tauri command wrapper
#[tracing::instrument(skip(state), fields(conversation_id = %conversation_id))]
pub async fn delete_conversation(
    state: State<'_, ConversationState>,
    conversation_id: String,
) -> Result<()> {
    delete_conversation_impl(state.chat_runtime(), conversation_id).await
}
