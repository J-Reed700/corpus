//! Past answers as a prompt replays them: every reference as its handle.

use std::collections::HashMap;
use std::sync::Arc;

use sourcework_core::application::services::harness::turn_work_summary::{
    TurnWorkSummary, WORK_SUMMARY_METADATA_KEY,
};
use sourcework_core::application::services::model_contract::kept::TurnNames;
use sourcework_core::domain::conversation::memory::{SourceMessage, SourceRole};
use sourcework_core::domain::conversation::MessageRole;
use sourcework_core::shared::error::Result;
use sourcework_core::shared::json_fields::fields_of;

use super::reply_text::ReplyText;
use super::{saved_sources, TurnSource};
use crate::conversation::ConversationServiceTrait;

/// What turns an answer saved before references into the text a prompt replays.
pub struct Replay<'a> {
    pub conv_service: &'a Arc<dyn ConversationServiceTrait>,
    pub names: &'a TurnNames,
    pub source: Option<&'a TurnSource>,
    pub context_tokens: usize,
    pub chars_per_token: f64,
}

impl Replay<'_> {
    /// An answer saved with references is already written as its handles. One
    /// saved before them is read once, against its own sources, which are named
    /// in the conversation in the order its answers come.
    pub async fn apply(&self, conversation_id: &str, recent: &mut [SourceMessage]) -> Result<()> {
        if !recent
            .iter()
            .any(|message| message.role == SourceRole::Assistant)
        {
            return Ok(());
        }
        let Some(aggregate) = self.conv_service.get_conversation(conversation_id).await? else {
            return Ok(());
        };
        let latest_assistant_id = aggregate
            .messages()
            .iter()
            .rev()
            .find(|saved| matches!(saved.role, MessageRole::Assistant))
            .map(|saved| saved.id.as_str());
        let mut replayed: HashMap<String, String> = HashMap::new();
        for saved in aggregate
            .messages()
            .iter()
            .filter(|saved| matches!(saved.role, MessageRole::Assistant))
        {
            let metadata = saved.metadata.as_deref().unwrap_or_default();
            // Attach the cross-turn tool-work summary ONLY to the latest
            // assistant message (the turn a user's `"continue"` continues
            // from), never to older historical assistant messages.
            let continuation_summary = (latest_assistant_id == Some(saved.id.as_str()))
                .then(|| {
                    TurnWorkSummary::from_metadata(&fields_of(
                        metadata,
                        &[WORK_SUMMARY_METADATA_KEY],
                    ))
                    .filter(|summary| summary.stop_reason.is_some())
                    .and_then(|summary| {
                        summary.render_for_context_window(self.context_tokens, self.chars_per_token)
                    })
                })
                .flatten();
            let references = fields_of(metadata, &["references"]);
            if ReplyText::stored(&saved.content, &references).is_some() {
                if let Some(summary_block) = continuation_summary {
                    replayed.insert(
                        saved.id.clone(),
                        format!("{}\n\n{summary_block}", saved.content),
                    );
                }
                continue;
            }
            let sources = saved_sources::read(metadata);
            let reply = ReplyText::legacy(self.names, self.source, &saved.content, &sources)?;
            let text = match continuation_summary {
                Some(summary_block) => format!("{}\n\n{summary_block}", reply.text),
                None => reply.text,
            };
            replayed.insert(saved.id.clone(), text);
        }
        for message in recent
            .iter_mut()
            .filter(|message| message.role == SourceRole::Assistant)
        {
            if let Some(text) = replayed.remove(&message.id) {
                message.replayed = Some(text);
            }
        }
        Ok(())
    }
}
