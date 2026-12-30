//! The first read: a library question asked with its best passages before it
//! is asked with everything the window holds.
//!
//! A local model reads a full window in half a minute and its best passages in
//! a few seconds, and the best passages answer most questions. The model says
//! when they do not, and the turn then sends the whole request, unchanged.
//! Nothing found for the turn is left out for good, and the whole request
//! opens with what the first one held, so a server that keeps its prompt
//! cache reads only the rest.

use super::assemble::RenderedPrompt;
use super::message::TurnMessage;
use super::prepare::PreparedTurn;
use super::*;
use crate::conversation::chat::tool_loop::READ_ON;
use sourcework_core::application::ports::llm_port::CompletionInput;
use sourcework_core::application::services::context_assembler::ContextPlan;

/// How many of a turn's best documents the first read shows. Not a limit on
/// what a question can read, only where reading starts: a model that needs
/// more is given everything the window holds. Forty answered nearly every
/// question of the retrieval set that the whole window did.
const FIRST_READ_DOCUMENTS: usize = 40;

/// The turn's request with only its best documents.
#[derive(Debug, Clone)]
pub(super) struct FirstRead {
    pub(super) input: Vec<CompletionInput>,
    /// The documents it carries, as indices into the message's evidence.
    pub(super) documents: Vec<usize>,
}

/// The first read for `plan`, or `None` when the turn should send the whole
/// request at once: research and a conversation about a folder read widely by
/// design, and a request that would not shrink by half saves too little to
/// risk asking twice.
pub(super) fn plan_first_read(
    turn: &PreparedTurn,
    flags: SearchFlags,
    prompt: &RenderedPrompt,
    plan: &ContextPlan,
) -> Option<FirstRead> {
    if flags.deep_research_mode || flags.force_web_search || turn.source.is_some() {
        return None;
    }
    shorter_request(prompt.message.as_ref()?, plan)
}

fn shorter_request(message: &TurnMessage, plan: &ContextPlan) -> Option<FirstRead> {
    // Web results rank below library passages, so keeping only the best
    // documents would hide every web page fetched for the turn.
    if message.has_web_results() {
        return None;
    }
    // The list of pages linked to the conversation ranks below them too, but
    // it is one short list on every turn of such a conversation: it goes
    // along, and is not among the passages counted as shown or waiting.
    let linked: Vec<usize> = message
        .linked_pages()
        .filter(|index| plan.kept_document_evidence_indices.contains(index))
        .into_iter()
        .collect();
    let closing = plan.closing.as_ref()?;
    let found = closing.documents().saturating_sub(linked.len());
    if found <= FIRST_READ_DOCUMENTS {
        return None;
    }
    let shorter = closing.with_best_documents(FIRST_READ_DOCUMENTS, &linked, |kept| {
        format!(
            "{}{}",
            message.render_first_read_frame(kept).trim_end(),
            read_on_instruction(kept.len().saturating_sub(linked.len()), found)
        )
    });
    let (whole, before) = plan.messages.split_last()?;
    if shorter.message.text().len() > whole.text().len() / 2 {
        return None;
    }
    let mut input = before.to_vec();
    input.push(shorter.message);
    Some(FirstRead {
        input,
        documents: shorter.documents,
    })
}

/// Said last, so it holds over the message's standing rule to call a tool or
/// report a gap when the passages fall short.
fn read_on_instruction(shown: usize, found: usize) -> String {
    format!(
        "\n\nReading so far: the passages above are the closest {shown} of the {found} found for \
this question; the others have not been shown to you yet. If these passages state everything the \
question asks for, answer it now. If they do not state it, state only part of it, or the question \
asks for everything on a subject (a full list, a count, a summary, or a comparison across \
documents), reply with exactly {READ_ON} and nothing else, and the other passages will be shown \
to you. Do not call a tool, and never answer from these passages alone that something is missing, \
not stated or not found."
    )
}

#[cfg(test)]
mod tests;
