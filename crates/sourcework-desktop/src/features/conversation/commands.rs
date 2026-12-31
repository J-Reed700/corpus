//! Thin commands for managing conversations: input validation here, business
//! logic in `ConversationService`.

use crate::infrastructure::security::SecurityContext;
use crate::interfaces::di::states::ConversationState;
use sourcework_core::domain::Conversation;
use sourcework_core::shared::error::{AppError, Result};
use tauri::State;

mod delete;
pub mod images;
mod rename;
mod space;
#[cfg(test)]
mod tests;

pub use delete::{delete_conversation, delete_conversation_impl};
pub use rename::{rename_conversation, rename_conversation_impl};
pub use space::create_conversation_space_impl;

/// `title` as a conversation's title is saved, whether it names a new
/// conversation or renames one, or why it cannot be one.
pub fn conversation_title(security: &SecurityContext, title: &str) -> Result<String> {
    security
        .input_validator()
        .validate_conversation_title(title)
        .map_err(|e| AppError::Other(format!("Invalid title: {}", e)))
}

/// Creates a conversation with a title and an optional system prompt.
///
/// # Errors
///
/// * `AppError::InvalidInput` - Title validation failed
/// * `AppError::Other` - Database error or service unavailable
pub async fn create_conversation_impl(
    state: &ConversationState,
    title: String,
    system_prompt: Option<String>,
) -> Result<Conversation> {
    let sanitized_title = conversation_title(&state.security_context, &title)?;
    let conversation = state
        .conversation_service
        .create_conversation(sanitized_title, system_prompt)
        .await?;

    Ok(conversation)
}

/// Tauri command wrapper
#[tracing::instrument(skip(state), fields(title = %title))]
pub async fn create_conversation(
    state: State<'_, ConversationState>,
    title: String,
    system_prompt: Option<String>,
) -> Result<Conversation> {
    create_conversation_impl(state.inner(), title, system_prompt).await
}

/// Lists conversations, most recently updated first, without their messages.
/// Without a `limit`, every conversation.
///
/// # Errors
///
/// * `AppError::InvalidInput` - `limit` below 1 or `offset` below 0
/// * `AppError::Other` - Database query failed
pub use sourcework_chat::conversation::queries::{get_conversation_impl, list_conversations_impl};

/// Tauri command wrapper
#[tracing::instrument(skip(state))]
pub async fn list_conversations(
    state: State<'_, ConversationState>,
    limit: Option<i64>,
    offset: Option<i64>,
) -> Result<Vec<Conversation>> {
    list_conversations_impl(state.chat_runtime(), limit, offset).await
}

/// Tauri command wrapper
#[tracing::instrument(skip(state), fields(conversation_id = %conversation_id))]
pub async fn get_conversation(
    state: State<'_, ConversationState>,
    conversation_id: String,
) -> Result<Option<Conversation>> {
    get_conversation_impl(state.chat_runtime(), conversation_id).await
}
