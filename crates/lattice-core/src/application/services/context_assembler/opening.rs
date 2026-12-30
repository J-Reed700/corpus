//! The part of a plan settled before anything optional is chosen (§10, steps
//! 1 to 5): the fixed costs, the memory that must be carried, and the recent
//! turns. Recall asks for it on its own, to learn what the prompt will leave
//! out before searching for it.

use super::{
    anchor, fixed_messages, prepared_memory_id, render, ActiveMemoryBudgetExceeded,
    BudgetAllocation, BudgetRequest, ContextAccounting, ContextAssembler, ContextRequest,
};
use crate::application::ports::conversation_memory::PreparedMemory;
use crate::application::ports::llm_port::CompletionInput;
use crate::domain::conversation::memory::MemoryReview;
use crate::shared::error::Result;

/// Which of [`ContextRequest::recent`] a plan carries word for word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CarriedRecent {
    /// The oldest message carried; every newer one is carried too. `None` when
    /// none is.
    pub from_sequence: Option<i64>,
    /// The conversation holds nothing older than what is carried.
    pub whole_transcript: bool,
}

/// What [`ContextAssembler::open`] settled.
pub(super) struct Opening {
    pub policy: CompletionInput,
    pub last: render::FinalUserMessage,
    pub allocation: BudgetAllocation,
    pub accounting: ContextAccounting,
    pub memory_section: Option<String>,
    pub used_memory_ids: Vec<String>,
    /// The working summary, not yet chosen for the prompt.
    pub summary: Option<anchor::SummaryCandidate>,
    pub recent: anchor::RecentWindow,
    /// Room left for the summary, recall and evidence.
    pub remaining: usize,
}

/// Mandatory memory selected for a turn, with its rendered section and token cost.
struct MandatoryMemorySelection {
    section: Option<String>,
    used_memory_ids: Vec<String>,
    mandatory_count: usize,
    tokens: usize,
}

impl ContextAssembler {
    /// Which recent messages [`Self::assemble_with_memory`] will carry for this
    /// request. Recall asks before it searches the rest of the conversation,
    /// so its own fields of `request` play no part in the answer.
    ///
    /// # Errors
    ///
    /// As [`Self::assemble`].
    pub fn carried_recent(
        &self,
        request: &ContextRequest<'_>,
        prepared: Option<&PreparedMemory>,
    ) -> Result<CarriedRecent> {
        let window = self.open(request, prepared)?.recent;
        Ok(CarriedRecent {
            from_sequence: window.messages.first().map(|(sequence, _)| *sequence),
            whole_transcript: window.holds_whole_transcript(request),
        })
    }

    /// The part of a plan settled before anything optional is chosen: the
    /// fixed costs, the memory that must be carried, and the recent turns.
    pub(super) fn open(
        &self,
        request: &ContextRequest<'_>,
        prepared: Option<&PreparedMemory>,
    ) -> Result<Opening> {
        // --- 1. fixed costs -------------------------------------------------
        // The date line and the request are the part of the final message no
        // eviction removes, so both are charged as fixed. Evidence rendered
        // into the request is not: it is added at step 8.
        let (policy, last) =
            fixed_messages(request.system_policy, request.current_input, request.today);

        let policy_tokens = self.count_input(&policy);
        let plan_for = |input_tokens: usize| {
            BudgetAllocation::plan(
                &request.capacity,
                &BudgetRequest::new(policy_tokens, request.tool_schema_tokens, input_tokens),
            )
        };
        // The longest wording is reserved. When that does not fit beside the
        // rest, eviction can still reach the wording with no evidence.
        let (longest, bare) = self.input_costs(request);
        let (allocation, current_tokens) = match plan_for(longest) {
            Ok(allocation) => (allocation, longest),
            Err(_) => (plan_for(bare)?, bare),
        };
        let mut accounting =
            ContextAccounting::from_allocation(&allocation, &request.capacity.model_identity);
        accounting.fixed_policy = policy_tokens;
        accounting.current_input = current_tokens;
        accounting.tool_schemas = request.tool_schema_tokens;

        // --- 2. mandatory memory -------------------------------------------
        let MandatoryMemorySelection {
            section: memory_section,
            used_memory_ids,
            mandatory_count,
            tokens: memory_tokens,
        } = self.select_mandatory_memory(request, prepared, &mut accounting);

        // --- 3. reserve the newest complete turn ---------------------------
        let newest_turn_tokens = request
            .recent
            .last()
            .map(|message| self.count_input(&render::render_recent(message)))
            .unwrap_or(0);

        // --- 4. validate mandatory capacity, borrowing if needed ----------
        // Only reserve the newest turn when that turn itself can fit in the
        // window; an oversized single historical turn is omitted after
        // compaction rather than starving active constraints into a deadlock.
        let reserved_turn_tokens = if newest_turn_tokens <= allocation.available {
            newest_turn_tokens
        } else {
            0
        };
        let ceiling = allocation.mandatory_ceiling_with_turn_reserved(reserved_turn_tokens);
        if memory_tokens > allocation.mandatory_memory {
            if memory_tokens > ceiling {
                // A real finite-context limit. Not resolved by dropping the
                // oldest restriction or truncating a negation.
                return Err(ActiveMemoryBudgetExceeded {
                    count: mandatory_count,
                    required: memory_tokens,
                    available: ceiling,
                }
                .into());
            }
            accounting.mandatory_borrowed = true;
        }
        accounting.active_memory = memory_tokens;

        // Room left for everything selectable after mandatory memory is paid.
        let mut remaining = allocation.available.saturating_sub(memory_tokens);

        // --- 5. recent whole turns ----------------------------------------
        // Chosen before the summary: the user's own turns outrank a model's
        // paraphrase of them, and whether the summary is needed at all depends
        // on how far back the window reaches. Newest first so the most recent
        // turn is the one that survives, then restored to chronological order.
        //
        // A transcript that fits whole is carried whole. Otherwise, with a
        // summary to carry, the window opens right after the last message it
        // covers and never reaches further back, even when there is room: the
        // summary and the oldest turns then stay the same from one turn to the
        // next, and each request extends the one before it. A summary too
        // large for its pool is not carried, so it anchors nothing, and nor
        // does one whose boundary cannot be placed.
        let summary = request
            .snapshot
            .filter(|snapshot| snapshot.is_usable())
            .and_then(|snapshot| {
                let section = render::render_summary(snapshot.summary.as_deref()?)?;
                let cost = self.section_cost(&section);
                Some((snapshot.summary_through_sequence, section, cost))
            });
        let recent_pool = allocation
            .recent_history
            .max(reserved_turn_tokens)
            .min(remaining);
        let recent = self.recent_window(
            request,
            summary.as_ref(),
            recent_pool,
            remaining,
            allocation.summary,
        );
        remaining = remaining.saturating_sub(recent.tokens);
        accounting.recent_history = recent.tokens;

        Ok(Opening {
            policy,
            last,
            allocation,
            accounting,
            memory_section,
            used_memory_ids,
            summary,
            recent,
            remaining,
        })
    }

    /// Loaded whole and validated against live source. An item whose evidence
    /// no longer resolves is not carried as fact: it is counted as a conflict
    /// and left out, because the alternative is quoting text the user does
    /// not have any more.
    fn select_mandatory_memory(
        &self,
        request: &ContextRequest<'_>,
        prepared: Option<&PreparedMemory>,
        accounting: &mut ContextAccounting,
    ) -> MandatoryMemorySelection {
        let (mut mandatory_blocks, mandatory_items, unresolvable) = match request.snapshot {
            Some(snapshot) if snapshot.is_usable() => self.render_items(snapshot, request.recent),
            _ => (Vec::new(), Vec::new(), 0),
        };
        let mut used_memory_ids: Vec<String> = mandatory_items
            .iter()
            .map(|item| item.id.as_str().to_owned())
            .collect();
        if let Some(prepared) = prepared {
            mandatory_blocks = prepared.mandatory.clone();
            used_memory_ids = prepared
                .mandatory
                .iter()
                .filter_map(|text| prepared_memory_id(text))
                .collect();
        }
        let mandatory_count = mandatory_blocks.len();
        accounting.active_mandatory_count = mandatory_count;
        accounting.active_conflict_count = if prepared.is_some() { 0 } else { unresolvable }
            + mandatory_items
                .iter()
                .filter(|item| item.review == MemoryReview::Ambiguous)
                .count();

        let section = render::render_memory_block(&mandatory_blocks);
        let tokens = section
            .as_deref()
            .map(|section| self.section_cost(section))
            .unwrap_or(0);
        MandatoryMemorySelection {
            section,
            used_memory_ids,
            mandatory_count,
            tokens,
        }
    }
}
