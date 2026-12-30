//! Thin Tauri stream facade over [`sourcework_chat::conversation::chat`].

pub use sourcework_chat::conversation::chat::*;

mod desktop;
pub use desktop::{app_event_sink, chat_with_conversation_impl, window_event_sink};
