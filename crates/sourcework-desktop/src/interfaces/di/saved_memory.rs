//! Lets chats find a memory saved on the Memory page by its meaning, as they do
//! one saved in a chat.

use super::{Container, DesktopChatRuntime};
use crate::features::conversation::chat::index_memory_note;
use crate::infrastructure::persistence::repositories::memory_page;
use sourcework_core::shared::persistence::Database;
use std::sync::Arc;
use tracing::warn;

/// Narrow indexer for memories saved from the Memory page or Hub, holding only
/// the database handle and the narrow [`DesktopChatRuntime`] (never a
/// [`Container`]).
#[derive(Clone)]
pub(crate) struct SavedMemoryIndexer {
    database: Database,
    chat_runtime: Arc<DesktopChatRuntime>,
}

impl SavedMemoryIndexer {
    pub(crate) fn new(database: Database, chat_runtime: Arc<DesktopChatRuntime>) -> Self {
        Self {
            database,
            chat_runtime,
        }
    }

    /// Embeds the words `item_id` rests on, in the background. The memory is
    /// saved either way: until this is done, chats find it by its words alone.
    pub(crate) async fn index_saved_memory(&self, item_id: &str) {
        let item = match memory_page::get_detail(&self.database, item_id).await {
            Ok(detail) => detail.item,
            Err(error) => {
                warn!(%error, item_id, "Could not read the saved memory to index it");
                return;
            }
        };
        if item.forgotten || item.state != "active" {
            return;
        }
        let Some(evidence) = item.evidence.into_iter().next() else {
            return;
        };
        if let Some(text) = evidence.text {
            index_memory_note(
                Arc::clone(&self.chat_runtime)
                    as Arc<dyn crate::features::conversation::chat::ports::ChatRuntime>,
                item.conversation_id,
                evidence.message_id,
                text,
            );
        }
    }
}

impl Container {
    /// Narrow saved-memory indexer holding only database + [`DesktopChatRuntime`].
    pub(crate) fn saved_memory_indexer(&self) -> SavedMemoryIndexer {
        SavedMemoryIndexer::new(self.database().clone(), self.chat_runtime())
    }

    /// Embeds the words `item_id` rests on, in the background. The memory is
    /// saved either way: until this is done, chats find it by its words alone.
    pub async fn index_saved_memory(&self, item_id: &str) {
        self.saved_memory_indexer()
            .index_saved_memory(item_id)
            .await;
    }
}
