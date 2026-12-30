//! A plan's final message, kept in the parts it was made of, so the same
//! request can be asked with fewer of its documents.

use crate::application::ports::llm_port::CompletionInput;

use super::{render, render_combined_evidence, KeptEvidenceBlock};

/// The final message of a [`super::ContextPlan`], before it was flattened.
#[derive(Debug, Clone)]
pub struct ClosingMessage {
    last: render::FinalUserMessage,
    /// Best first, as the message carries them.
    blocks: Vec<KeptEvidenceBlock>,
}

/// A final message carrying only its best documents.
#[derive(Debug, Clone)]
pub struct ShorterMessage {
    pub message: CompletionInput,
    /// Indices into `ContextRequest::document_evidence`, ascending.
    pub documents: Vec<usize>,
}

impl ClosingMessage {
    pub(super) fn new(last: render::FinalUserMessage, blocks: Vec<KeptEvidenceBlock>) -> Self {
        Self { last, blocks }
    }

    /// How many documents the message carries.
    pub fn documents(&self) -> usize {
        self.blocks
            .iter()
            .filter(|block| block.doc_index.is_some())
            .count()
    }

    /// The message with its `keep` best documents, the ones at `always`
    /// whatever their rank, and every saved memory, asking what `input` says
    /// for those documents. It is the whole message byte for byte up to the
    /// first document left out, so a server that has read one of the two reads
    /// only the rest of the other.
    pub fn with_best_documents(
        &self,
        keep: usize,
        always: &[usize],
        input: impl FnOnce(&[usize]) -> String,
    ) -> ShorterMessage {
        let mut documents = Vec::with_capacity(keep.min(self.blocks.len()) + always.len());
        let mut best = 0;
        let blocks: Vec<KeptEvidenceBlock> = self
            .blocks
            .iter()
            .filter(|block| match block.doc_index {
                Some(index) if always.contains(&index) => {
                    documents.push(index);
                    true
                }
                Some(index) if best < keep => {
                    best += 1;
                    documents.push(index);
                    true
                }
                Some(_) => false,
                None => true,
            })
            .cloned()
            .collect();
        documents.sort_unstable();
        let mut last = self.last.clone();
        last.evidence = render_combined_evidence(&blocks, None);
        last.set_input(input(&documents));
        ShorterMessage {
            message: last.render(),
            documents,
        }
    }
}
