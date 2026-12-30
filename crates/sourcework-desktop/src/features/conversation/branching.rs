//! Thin Tauri window adapter over [`sourcework_chat::conversation::branching`].

pub use sourcework_chat::conversation::branching::*;

use super::chat::{window_event_sink, ChatResponse, ToolPreferences};
use crate::features::conversation::chat::ports::ChatRuntime;
use sourcework_core::domain::models::model_ref::ModelRef;
use sourcework_core::shared::ipc::ApiError;

/// `model` answers this regeneration only; the chat's choice is untouched.
pub async fn regenerate_response_impl(
    runtime: &dyn ChatRuntime,
    conversation_id: String,
    tool_preferences: Option<ToolPreferences>,
    request_id: Option<String>,
    model: Option<ModelRef>,
    window: tauri::Window,
) -> Result<ChatResponse, ApiError> {
    regenerate_response_with_sink(
        runtime,
        conversation_id,
        tool_preferences,
        request_id,
        model,
        window_event_sink(window),
    )
    .await
}
