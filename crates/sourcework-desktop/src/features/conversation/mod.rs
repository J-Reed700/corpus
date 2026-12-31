//! # Conversation desktop shell facade
//!
//! Thin Tauri shell over [`sourcework_chat::conversation`]: Tauri command handlers
//! (`commands`, `plugin`, `plugin_impl`), DI wiring (`di`), and Tauri window
//! stream adapters (`chat::desktop`, `branching`).

pub use sourcework_chat::conversation::{
    branching_dto, compaction, dto, handoff, knowledge_dto, memory, memory_dto,
    message_bookmark_dto, repository, service, space_dto, synthesis, tangent_dto, use_cases,
    workspace_dto, ConversationCreator, ConversationLifecycle, ConversationMessageStore,
    ConversationReferenceStore, ConversationServiceTrait, ConversationTurnStore,
};

pub mod branching;
pub mod chat;
pub mod commands;
pub mod di;
pub mod plugin;
pub mod plugin_impl;

#[cfg(test)]
mod desktop_tests;
