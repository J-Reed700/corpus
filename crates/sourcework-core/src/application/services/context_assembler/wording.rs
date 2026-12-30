//! A live input that says what evidence travels with it.
//!
//! The evidence is chosen after the input is priced, and the input's words
//! follow from the choice: a caller's rules for a passage go with the passage,
//! and a cut has to be said.

use crate::application::ports::llm_port::TEMPLATE_TOKENS_FOR_ANSWER;

use super::{render, ContextAssembler, ContextRequest, Layout};

/// The live input for the document evidence carried, named by its indices in
/// [`ContextRequest::document_evidence`], in ascending order.
pub type EvidenceWording<'a> = &'a (dyn Fn(&[usize]) -> String + Send + Sync);

impl ContextAssembler {
    /// What the live input costs at its longest, and with no evidence at all.
    pub(super) fn input_costs(&self, request: &ContextRequest<'_>) -> (usize, usize) {
        let cost = |input: &str| {
            let message = render::FinalUserMessage::new(input, request.today).tail_message();
            self.count_input(&message)
                .saturating_add(TEMPLATE_TOKENS_FOR_ANSWER)
        };
        let whole = cost(request.current_input);
        let Some(wording) = request.input_for_evidence else {
            return (whole, whole);
        };
        // All but the lowest-ranked item: the most a cut input can have to
        // say, beside the note that something was left out.
        let mut by_rank: Vec<(usize, f32)> = request
            .document_evidence
            .iter()
            .enumerate()
            .map(|(index, item)| (index, item.rank))
            .collect();
        by_rank.sort_by(|(_, a), (_, b)| b.total_cmp(a));
        by_rank.pop();
        let mut most: Vec<usize> = by_rank.into_iter().map(|(index, _)| index).collect();
        most.sort_unstable();
        let bare = cost(&wording(&[]));
        (whole.max(cost(&wording(&most))).max(bare), bare)
    }
}

impl Layout<'_> {
    /// The indices of the document evidence carried, ascending.
    pub(super) fn document_indices(&self) -> Vec<usize> {
        let mut indices: Vec<usize> = self
            .evidence_blocks
            .iter()
            .filter_map(|entry| entry.doc_index)
            .collect();
        indices.sort_unstable();
        indices
    }

    /// Makes the live input speak of the evidence carried now.
    pub(super) fn reword_input(&mut self) {
        if let Some(wording) = self.input_for_evidence {
            let input = wording(&self.document_indices());
            self.last.set_input(input);
        }
    }
}
