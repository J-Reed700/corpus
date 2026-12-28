//! The single owner of what reaches the model (design:
//! `docs/design/2026-09-19-conversation-memory.md` §10). Every caller goes
//! through [`ContextAssembler::assemble`], whose eviction loop is the one
//! place the order things are given up in is written down: optional material
//! first, in rank order, evidence included even when rendered into the
//! current message ([`InlineEvidence`]). The current input and active
//! constraints are kept, and dropping unprocessed messages marks the plan as
//! needing compaction.
//!
//! The rendered order serves the server's prompt cache: the system policy,
//! the summary when older turns are out of the window, the verbatim recent
//! turns, then one user message with everything that depends on this turn.
//! The window is anchored right after the summary's last message, so turns
//! extend an unchanged prefix; when it no longer fits, the plan asks for a
//! refold ([`ContextPlan::summary_refold`]).

mod anchor;
pub mod budget;
pub mod plan;
pub mod render;
mod wording;

use crate::application::ports::llm_port::{
    CompletionInput, TEMPLATE_TOKENS_FOR_ANSWER, TEMPLATE_TOKENS_PER_MESSAGE,
};
use crate::domain::conversation::memory::{MemoryItem, MemorySnapshot, SourceMessage};
use crate::shared::error::{AppError, Result};

pub use budget::{
    ActiveMemoryBudgetExceeded, BudgetAllocation, BudgetError, BudgetRequest, EvidenceBudget,
    EvidenceShare, HistoryCharge, ModelCapacity, PromptBudgetExceeded, TokenAccounting,
    MIN_USABLE_CAPACITY,
};
pub use plan::{ContextAccounting, ContextPlan, RecallDiagnostics, SelectedPassage};
pub use render::MEMORY_USE_POLICY;
pub use wording::EvidenceWording;

/// Counts tokens for the active continuation model.
pub type TokenCounter = std::sync::Arc<dyn Fn(&str) -> usize + Send + Sync>;

/// A ranked piece of optional evidence from documents or the web.
///
/// Ranked because eviction is by rank: when a request will not fit, the
/// lowest-ranked evidence goes first, and something has to define "lowest".
#[derive(Debug, Clone, PartialEq)]
pub struct RankedEvidence {
    pub label: String,
    pub content: String,
    /// Higher is better. Ties break on insertion order.
    pub rank: f32,
}

impl RankedEvidence {
    /// The item as the supporting-material section carries it.
    pub fn block(&self) -> String {
        format!("- {}\n{}", self.label, self.content)
    }
}

/// Evidence the caller renders into the current message itself.
///
/// The chat turn numbers its passages and wraps them in its own template, so
/// they reach the assembler inside the message rather than as
/// [`RankedEvidence`]. They are optional all the same. The request's
/// `current_input` is the message without them, and that is what the budget
/// charges as fixed; the evidence is charged after the history, and when the
/// request will not fit, the lowest-ranked items are given up first.
#[derive(Clone, Copy)]
pub struct InlineEvidence<'a> {
    /// How many items the message can carry, best first.
    pub items: usize,
    /// The message carrying the best `keep` items, for `keep` in
    /// `1..=items`. It is not called with zero: that message is
    /// `current_input`.
    pub render: &'a (dyn Fn(usize) -> String + Send + Sync),
}

/// Everything the assembler needs for one turn.
pub struct ContextRequest<'a> {
    pub conversation_id: &'a str,
    /// The real application/space/conversation policy. Budgeted as policy.
    pub system_policy: &'a str,
    /// The user's message for this turn, exactly as submitted. With
    /// `inline_evidence`, the message as it reads with none of that evidence.
    pub current_input: &'a str,
    /// For a message whose words depend on the `document_evidence` carried;
    /// `current_input` is then the one for all of it.
    pub input_for_evidence: Option<EvidenceWording<'a>>,
    /// Evidence rendered into the current message, when the caller has any.
    pub inline_evidence: Option<InlineEvidence<'a>>,
    /// Cost of the tool schemas actually being sent.
    pub tool_schema_tokens: usize,
    /// One consistent memory read. `None` when memory is unavailable or
    /// rebuilding: the turn still runs, it simply has no ledger.
    pub snapshot: Option<&'a MemorySnapshot>,
    /// Candidate recent messages, chronological, oldest first. The current
    /// input must not appear here — it is supplied separately and rendered once.
    pub recent: &'a [SourceMessage],
    /// True when `recent` begins at the conversation's first message. A window
    /// that keeps its oldest entry then carries the whole transcript, and the
    /// summary would only repeat it. `false` when unknown.
    pub recent_reaches_start: bool,
    /// Sequence through which extraction has processed. A recent message at or
    /// below this has a durable memory record; one above it does not, so
    /// dropping it would lose the only copy.
    pub processed_through_sequence: i64,
    /// Passages recalled from the original transcript, best first.
    pub recalled: Vec<SelectedPassage>,
    pub retrieval: RecallDiagnostics,
    /// Human-readable outcome of the automatic history search. Kept as a
    /// separate user-role note so a miss or unavailable index is not mistaken
    /// for evidence, and included in the same bounded recall allocation.
    pub recall_status: Option<&'a str>,
    /// Document and web evidence, any order; ranked for eviction.
    pub document_evidence: Vec<RankedEvidence>,
    /// The user's local date for the date line. Supplied by the caller so a
    /// plan stays a function of its request.
    pub today: chrono::NaiveDate,
    pub capacity: ModelCapacity,
}

/// Assembles bounded, typed model input against one budget.
pub struct ContextAssembler {
    count_tokens: TokenCounter,
}

impl ContextAssembler {
    pub fn new(count_tokens: TokenCounter) -> Self {
        Self { count_tokens }
    }

    fn count(&self, text: &str) -> usize {
        (self.count_tokens)(text)
    }

    /// The fixed parts of a request, priced as [`Self::assemble`] prices
    /// them: the policy with the memory rules appended, the tool schemas, and
    /// the current message under its date line, with nothing a plan may cut.
    ///
    /// A caller that sizes evidence before the request exists plans with
    /// this, so the room it hands out is the room assembly will find.
    pub fn fixed_parts(
        &self,
        system_policy: &str,
        current_input: &str,
        tool_schema_tokens: usize,
        today: chrono::NaiveDate,
    ) -> BudgetRequest {
        let (policy, last) = fixed_messages(system_policy, current_input, today);
        BudgetRequest::new(
            self.count_input(&policy),
            tool_schema_tokens,
            self.count_input(&last.tail_message())
                .saturating_add(TEMPLATE_TOKENS_FOR_ANSWER),
        )
    }

    fn count_input(&self, input: &CompletionInput) -> usize {
        match input {
            CompletionInput::Message { role, content } => {
                // Role names and the provider's per-message framing are real
                // tokens. Counting only content is how a prompt that "fits"
                // gets rejected.
                self.count(role) + self.count(content) + MESSAGE_FRAMING_TOKENS
            }
            // Pictures cost what their declared geometry charges, never the
            // characters of their bytes.
            CompletionInput::Multimodal { role, .. } => {
                self.count(role)
                    + self.count(&input.text())
                    + input.image_tokens()
                    + MESSAGE_FRAMING_TOKENS
            }
            CompletionInput::ToolCall {
                name, arguments, ..
            } => self.count(name) + self.count(&arguments.to_string()) + MESSAGE_FRAMING_TOKENS,
            CompletionInput::ToolResult { output, .. } => {
                self.count(output) + MESSAGE_FRAMING_TOKENS
            }
            CompletionInput::Native { value } => {
                self.count(&value.to_string()) + MESSAGE_FRAMING_TOKENS
            }
        }
    }

    /// Select and render one bounded request.
    ///
    /// # Errors
    ///
    /// - [`AppError::InvalidConfig`] when the model is too small to use.
    /// - [`AppError::InvalidInput`] when the policy, tools and current message
    ///   alone exceed the input budget — including the case where a single
    ///   pasted message is larger than the window. It is never clipped.
    ///   Evidence rendered into the message is not part of that check: it is
    ///   cut before anything is refused.
    /// - [`AppError::InvalidState`] carrying [`ActiveMemoryBudgetExceeded`] when
    ///   the genuinely active requirements do not fit even after borrowing.
    pub fn assemble(&self, request: &ContextRequest<'_>) -> Result<ContextPlan> {
        self.assemble_with_memory(request, None)
    }

    pub fn assemble_with_memory(
        &self,
        request: &ContextRequest<'_>,
        prepared: Option<&crate::application::ports::conversation_memory::PreparedMemory>,
    ) -> Result<ContextPlan> {
        // --- 1. fixed costs -------------------------------------------------
        // The date line and the request are the part of the final message no
        // eviction removes, so both are charged as fixed. Evidence rendered
        // into the request is not: it is added at step 8.
        let (policy_message, mut last) =
            fixed_messages(request.system_policy, request.current_input, request.today);

        let policy_tokens = self.count_input(&policy_message);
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
            mut used_memory_ids,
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
        let anchor::RecentWindow {
            messages: recent_messages,
            tokens: recent_tokens,
            oldest_kept_sequence,
            anchored_after,
        } = self.recent_window(
            request,
            summary.as_ref(),
            recent_pool,
            remaining,
            allocation.summary,
        );
        remaining = remaining.saturating_sub(recent_tokens);
        accounting.recent_history = recent_tokens;

        // Any eligible message above the watermark that did not fit exists
        // nowhere else: there is no memory record of it and no summary covering
        // it. Dropping it is the silent-truncation failure this design exists to
        // remove, so the turn asks for compaction instead.
        let dropped_unprocessed = request
            .recent
            .iter()
            .filter(|message| message.sequence > request.processed_through_sequence)
            .any(|message| {
                oldest_kept_sequence == i64::MAX || message.sequence < oldest_kept_sequence
            });

        // --- 6. working summary --------------------------------------------
        let summary_section = Self::select_working_summary(
            request,
            summary,
            oldest_kept_sequence,
            allocation.summary,
            &mut remaining,
            &mut accounting,
        );

        // --- 7. recalled passages -----------------------------------------
        let (recalled_section, retrieval) =
            self.select_recalled_passages(request, &mut remaining, &mut accounting);

        // --- 8. document and web evidence ----------------------------------
        let inline = request.inline_evidence.filter(|inline| inline.items > 0);
        let (evidence_section, kept_evidence_blocks) =
            self.select_ranked_evidence(request, prepared, inline, remaining, &mut accounting);

        // --- 9. render, query-dependent material last ----------------------
        last.summary = summary_section;
        last.recalled = recalled_section;
        last.memory = memory_section;
        last.evidence = evidence_section;
        let mut layout = Layout {
            policy: policy_message,
            recent: recent_messages,
            last,
            evidence_blocks: kept_evidence_blocks,
            inline: inline.map(|inline| InlineCut {
                evidence: inline,
                kept: inline.items,
            }),
            input_for_evidence: request.input_for_evidence,
        };
        layout.reword_input();
        accounting.total_input = self.measure(&layout, request.tool_schema_tokens);

        // Counting the serialized result can exceed the budget even after the
        // per-pool arithmetic said it would not, because framing estimates are
        // estimates. Optional material is evicted in rank order until it fits.
        let evicted_sequences =
            self.evict_until_fits(&mut layout, &mut accounting, request.tool_schema_tokens);
        used_memory_ids.extend(
            layout
                .evidence_blocks
                .iter()
                .filter_map(|entry| entry.optional_memory_id.clone()),
        );
        let kept_document_evidence_indices = layout.document_indices();
        let dropped_unprocessed = dropped_unprocessed
            || evicted_sequences
                .iter()
                .any(|sequence| *sequence > request.processed_through_sequence);
        // Measured on the window as sent, after overflow eviction, which can
        // move its start too.
        let summary_refold = self.summary_refold(request, &layout.recent, anchored_after);

        Ok(ContextPlan {
            messages: layout.into_messages(),
            memory_revision: request
                .snapshot
                .map(|snapshot| snapshot.state.memory_revision)
                .unwrap_or(0),
            transcript_revision: request
                .snapshot
                .map(|snapshot| snapshot.transcript_revision)
                .unwrap_or(0),
            accounting,
            retrieval,
            compaction_required: dropped_unprocessed,
            summary_refold,
            max_output_tokens: allocation.output_reserved,
            used_memory_ids,
            kept_document_evidence_indices,
        })
    }

    /// Loaded whole and validated against live source. An item whose evidence
    /// no longer resolves is not carried as fact: it is counted as a conflict
    /// and left out, because the alternative is quoting text the user does
    /// not have any more.
    fn select_mandatory_memory(
        &self,
        request: &ContextRequest<'_>,
        prepared: Option<&crate::application::ports::conversation_memory::PreparedMemory>,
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
                .filter(|item| {
                    item.review == crate::domain::conversation::memory::MemoryReview::Ambiguous
                })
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

    /// Carried only once older turns have left the window. While the window
    /// still holds the whole transcript the summary would only repeat text
    /// the model has verbatim, and a request without it stays append-only
    /// from the first turn.
    fn select_working_summary(
        request: &ContextRequest<'_>,
        summary: Option<(Option<i64>, String, usize)>,
        oldest_kept_sequence: i64,
        summary_budget: usize,
        remaining: &mut usize,
        accounting: &mut ContextAccounting,
    ) -> Option<String> {
        let window_reaches_start = request.recent_reaches_start
            && request
                .recent
                .first()
                .is_none_or(|first| oldest_kept_sequence == first.sequence);
        let (_, section, cost) = summary.filter(|_| !window_reaches_start)?;
        // Dropped whole rather than sliced: cutting a summary mid-clause
        // can invert a condition it was describing.
        if cost <= summary_budget.min(*remaining) {
            accounting.summary = cost;
            *remaining -= cost;
            Some(section)
        } else {
            accounting.evicted.push("summary".into());
            None
        }
    }

    /// Recall was sized to its share when it was searched; here it may use
    /// whatever the pools above left, ahead of any document. A passage too
    /// long for what is left is passed over, not the end of recall: the
    /// shorter ones after it still go in, and the ones left out are named
    /// by message id so they can be read.
    fn select_recalled_passages(
        &self,
        request: &ContextRequest<'_>,
        remaining: &mut usize,
        accounting: &mut ContextAccounting,
    ) -> (Option<String>, RecallDiagnostics) {
        let status_cost = render::render_recalled(&[], request.recall_status, &[])
            .map(|section| self.section_cost(&section))
            .unwrap_or(0);
        let passage_pool = remaining.saturating_sub(status_cost);
        // Indexes into `request.recalled`, so both lists stay in rank order.
        let mut kept: Vec<usize> = Vec::new();
        let mut left_out: Vec<usize> = Vec::new();
        let mut recall_tokens = 0usize;
        for (index, passage) in request.recalled.iter().enumerate() {
            let cost = self.count(&passage.text) + MESSAGE_FRAMING_TOKENS;
            if recall_tokens + cost > passage_pool {
                left_out.push(index);
                continue;
            }
            recall_tokens += cost;
            kept.push(index);
        }
        let render_recall = |kept: &[usize], left_out: &[usize]| {
            let passages: Vec<SelectedPassage> = kept
                .iter()
                .filter_map(|&index| request.recalled.get(index).cloned())
                .collect();
            let ids: Vec<&str> = left_out
                .iter()
                .filter_map(|&index| request.recalled.get(index))
                .map(|passage| passage.message_id.as_str())
                .collect();
            render::render_recalled(&passages, request.recall_status, &ids)
        };
        // The note naming what was left out costs room too: the lowest-ranked
        // passages give way to it until the section fits.
        let mut recalled_section = render_recall(&kept, &left_out);
        while let Some(section) = &recalled_section {
            let cost = self.section_cost(section);
            if cost <= *remaining {
                accounting.recall = cost;
                *remaining -= cost;
                break;
            }
            let Some(last) = kept.pop() else {
                accounting.evicted.push("recall".into());
                recalled_section = None;
                break;
            };
            left_out.push(last);
            left_out.sort_unstable();
            recalled_section = render_recall(&kept, &left_out);
        }
        if !left_out.is_empty() {
            accounting
                .evicted
                .push(format!("recall:{}", left_out.len()));
        }
        let recalled: Vec<SelectedPassage> = kept
            .iter()
            .filter_map(|&index| request.recalled.get(index).cloned())
            .collect();
        let mut retrieval = request.retrieval.clone();
        retrieval.passages_selected = recalled.len();
        retrieval.selected_message_ids = recalled
            .iter()
            .map(|passage| passage.message_id.clone())
            .collect();
        (recalled_section, retrieval)
    }

    /// Document, web, saved-memory, and inline evidence all render inside the
    /// pre-`[current message]` supporting-material section, never inside
    /// `[current message]`. Untrusted evidence gets whatever room the history
    /// left and gives way lowest-ranked first instead of refusing the turn.
    fn select_ranked_evidence(
        &self,
        request: &ContextRequest<'_>,
        prepared: Option<&crate::application::ports::conversation_memory::PreparedMemory>,
        inline: Option<InlineEvidence<'_>>,
        remaining: usize,
        accounting: &mut ContextAccounting,
    ) -> (Option<String>, Vec<KeptEvidenceBlock>) {
        let inline_text = inline.map(|inline| (inline.render)(inline.items));
        let inline_tokens = inline_text
            .as_deref()
            .filter(|text| !text.is_empty())
            .map_or(0, |text| self.section_cost(text));

        let optional: Vec<RankedEvidence> = prepared
            .into_iter()
            .flat_map(|p| &p.optional)
            .enumerate()
            .map(|(index, content)| RankedEvidence {
                label: SAVED_MEMORY_LABEL.into(),
                content: content.clone(),
                rank: 1.0 / (index + 1) as f32,
            })
            .collect();
        let mut evidence: Vec<(Option<usize>, &RankedEvidence)> = request
            .document_evidence
            .iter()
            .enumerate()
            .map(|(idx, item)| (Some(idx), item))
            .chain(optional.iter().map(|item| (None, item)))
            .collect();
        let finite_rank = |rank: f32| {
            if rank.is_finite() {
                rank
            } else {
                f32::NEG_INFINITY
            }
        };
        evidence.sort_by(|(_, a), (_, b)| finite_rank(b.rank).total_cmp(&finite_rank(a.rank)));

        let mut kept_blocks = Vec::new();
        let mut evidence_tokens = 0usize;
        // Everything the history left, not only the evidence share: room a
        // memory pool reserved and did not use goes to saved memories and ranked
        // evidence. The pools are charged first and every recalled passage that
        // fit was taken above, so a document only gets room no recalled passage
        // could use.
        let evidence_pool = remaining.saturating_sub(inline_tokens);
        // Documents are cut from the lowest rank up: once one does not fit, no
        // weaker one is read in its place. Saved memories, which rank below
        // them all, may still use the room left.
        let mut documents_cut = false;
        for (doc_index, item) in evidence {
            let block = item.block();
            let cost = self.count(&block) + MESSAGE_FRAMING_TOKENS;
            let is_document = doc_index.is_some();
            if (is_document && documents_cut) || evidence_tokens + cost > evidence_pool {
                documents_cut |= is_document;
                accounting.evicted.push(format!("evidence:{}", item.label));
                continue;
            }
            evidence_tokens += cost;
            let optional_memory_id = if doc_index.is_none() && item.label == SAVED_MEMORY_LABEL {
                accounting.optional_selected_count += 1;
                prepared_memory_id(&item.content)
            } else {
                None
            };
            kept_blocks.push(KeptEvidenceBlock {
                label: item.label.clone(),
                block,
                doc_index,
                optional_memory_id,
            });
        }
        let evidence_section = render_combined_evidence(&kept_blocks, inline_text.as_deref());
        accounting.document_evidence = evidence_section
            .as_deref()
            .map_or(0, |section| self.section_cost(section));
        accounting.inline_evidence_kept = inline.map_or(0, |inline| inline.items);
        (evidence_section, kept_blocks)
    }

    /// A section of the final message, priced as the message it would be on
    /// its own: the framing estimate also covers the separator and its header.
    fn section_cost(&self, section: &str) -> usize {
        self.count(section) + MESSAGE_FRAMING_TOKENS
    }

    /// The whole request as it would be sent, tool schemas and reply framing included.
    fn measure(&self, layout: &Layout, tool_schema_tokens: usize) -> usize {
        let history: usize = layout
            .recent
            .iter()
            .map(|(_, message)| self.count_input(message))
            .sum();
        self.count_input(&layout.policy)
            .saturating_add(history)
            .saturating_add(self.count_input(&layout.last.render()))
            .saturating_add(TEMPLATE_TOKENS_FOR_ANSWER)
            .saturating_add(tool_schema_tokens)
    }

    /// Render every mandatory item, resolving evidence against live source.
    ///
    /// Returns `(blocks, items_rendered, unresolvable_count)`.
    fn render_items(
        &self,
        snapshot: &MemorySnapshot,
        recent: &[SourceMessage],
    ) -> (Vec<String>, Vec<MemoryItem>, usize) {
        // Recent messages are already in hand; anything else has to come from
        // the snapshot's own evidence, which carries the digest it was recorded
        // against. A span with no live content available resolves to nothing,
        // which is the correct answer — not a cached quotation.
        let by_id: std::collections::HashMap<&str, SourceMessage> = recent
            .iter()
            .map(|message| (message.id.as_str(), message.memory_view()))
            .collect();

        let mut blocks = Vec::new();
        let mut rendered = Vec::new();
        let mut unresolvable = 0usize;
        for item in snapshot.mandatory_items() {
            match render::render_memory_item(item, |message_id| {
                by_id
                    .get(message_id)
                    .map(|message| message.content.as_str())
            }) {
                Some(block) => {
                    blocks.push(block);
                    rendered.push(item.clone());
                }
                None => unresolvable += 1,
            }
        }
        (blocks, rendered, unresolvable)
    }

    /// Drop optional material, lowest value first, until the request fits.
    ///
    /// The order is fixed and deliberate: ranked document/saved-memory evidence
    /// (lowest-ranked item first), then inline evidence (lowest-ranked item
    /// first), then recalled passages, then the summary, then the oldest recent
    /// messages (including an oversized lone turn so compaction can recover it
    /// rather than deadlocking the conversation). Returned source sequences let
    /// the caller flag any unprocessed originals removed here. The system
    /// policy, active memory, and the current input are preserved.
    fn evict_until_fits(
        &self,
        layout: &mut Layout,
        accounting: &mut ContextAccounting,
        tool_schema_tokens: usize,
    ) -> Vec<i64> {
        let mut inline_text = layout
            .inline
            .as_ref()
            .filter(|cut| cut.kept > 0)
            .map(|cut| (cut.evidence.render)(cut.kept));
        if !accounting.fits() && !layout.evidence_blocks.is_empty() {
            let mut last_tokens = self.count_input(&layout.last.render());
            while !accounting.fits() {
                let Some(dropped) = layout.evidence_blocks.pop() else {
                    break;
                };
                if dropped.optional_memory_id.is_some() {
                    accounting.optional_selected_count =
                        accounting.optional_selected_count.saturating_sub(1);
                }
                accounting
                    .evicted
                    .push(format!("overflow:evidence:{}", dropped.label));
                layout.reword_input();
                layout.last.evidence =
                    render_combined_evidence(&layout.evidence_blocks, inline_text.as_deref());
                accounting.document_evidence = layout
                    .last
                    .evidence
                    .as_deref()
                    .map_or(0, |section| self.section_cost(section));
                let tokens = self.count_input(&layout.last.render());
                accounting.total_input = accounting
                    .total_input
                    .saturating_sub(last_tokens)
                    .saturating_add(tokens);
                last_tokens = tokens;
            }
        }
        // One item at a time, so a window that holds most of the turn's
        // evidence still carries most of it. Evidence lives strictly in
        // `last.evidence` before `[current message]`, never in `last.input`.
        if let Some(cut) = layout.inline.as_mut() {
            let carried = cut.kept;
            let mut last_tokens = self.count_input(&layout.last.render());
            while !accounting.fits() && cut.kept > 0 {
                cut.kept -= 1;
                inline_text = (cut.kept > 0).then(|| (cut.evidence.render)(cut.kept));
                layout.last.evidence =
                    render_combined_evidence(&layout.evidence_blocks, inline_text.as_deref());
                accounting.document_evidence = layout
                    .last
                    .evidence
                    .as_deref()
                    .map_or(0, |section| self.section_cost(section));
                let tokens = self.count_input(&layout.last.render());
                accounting.total_input = accounting
                    .total_input
                    .saturating_sub(last_tokens)
                    .saturating_add(tokens);
                last_tokens = tokens;
            }
            if cut.kept < carried {
                accounting.evicted.push(format!(
                    "overflow:turn-evidence:{} of {}",
                    carried - cut.kept,
                    cut.evidence.items
                ));
            }
            accounting.inline_evidence_kept = cut.kept;
        }
        if !accounting.fits() && layout.last.recalled.take().is_some() {
            accounting.recall = 0;
            accounting.evicted.push("overflow:recall".into());
            accounting.total_input = self.measure(layout, tool_schema_tokens);
        }
        if !accounting.fits() && layout.last.summary.take().is_some() {
            accounting.summary = 0;
            accounting.evicted.push("overflow:summary".into());
            accounting.total_input = self.measure(layout, tool_schema_tokens);
        }

        // Track source identity through final eviction, too. This pass can
        // remove a message that survived the initial selection, including an
        // oversized lone recent turn; the caller must compact before sending if
        // that original is above the watermark.
        let mut evicted_sequences = Vec::new();
        let mut drop_count = 0usize;
        for (sequence, candidate) in &layout.recent {
            if accounting.fits() {
                break;
            }
            let cost = self.count_input(candidate);
            accounting.total_input = accounting.total_input.saturating_sub(cost);
            accounting.recent_history = accounting.recent_history.saturating_sub(cost);
            accounting.evicted.push("overflow:recent".into());
            evicted_sequences.push(*sequence);
            drop_count += 1;
        }
        if drop_count > 0 {
            layout.recent.drain(..drop_count);
        }
        evicted_sequences
    }
}

/// Mandatory memory selected for a turn, with its rendered section and token cost.
struct MandatoryMemorySelection {
    section: Option<String>,
    used_memory_ids: Vec<String>,
    mandatory_count: usize,
    tokens: usize,
}

/// One ranked evidence block carried inside `FinalUserMessage::evidence`,
/// retaining its source provenance so overflow eviction drops lowest-ranked
/// items one by one and reports exactly what survived.
struct KeptEvidenceBlock {
    label: String,
    block: String,
    doc_index: Option<usize>,
    optional_memory_id: Option<String>,
}

fn render_combined_evidence(
    blocks: &[KeptEvidenceBlock],
    inline_text: Option<&str>,
) -> Option<String> {
    let mut all = Vec::with_capacity(blocks.len() + usize::from(inline_text.is_some()));
    for entry in blocks {
        all.push(entry.block.clone());
    }
    if let Some(text) = inline_text.filter(|text| !text.is_empty()) {
        all.push(text.to_owned());
    }
    render::render_evidence(&all)
}

/// A plan's messages before they are flattened, kept in parts so overflow
/// eviction removes material by what it is rather than by matching text a
/// user could also have typed.
struct Layout<'a> {
    policy: CompletionInput,
    /// Verbatim turns, oldest first, beside their source sequence.
    recent: Vec<(i64, CompletionInput)>,
    last: render::FinalUserMessage,
    /// Ranked evidence blocks inside `last.evidence`, highest-ranked first.
    evidence_blocks: Vec<KeptEvidenceBlock>,
    /// Evidence supplied via `InlineEvidence`, rendered into `last.evidence`.
    inline: Option<InlineCut<'a>>,
    /// How `last`'s input reads for the documents among `evidence_blocks`.
    input_for_evidence: Option<EvidenceWording<'a>>,
}

/// The caller-rendered evidence and how many items the request still carries.
struct InlineCut<'a> {
    evidence: InlineEvidence<'a>,
    kept: usize,
}

/// The system policy and the final message as they stand before anything
/// optional is chosen: the policy with the memory rules appended, and the
/// current input under its date line.
fn fixed_messages(
    system_policy: &str,
    current_input: &str,
    today: chrono::NaiveDate,
) -> (CompletionInput, render::FinalUserMessage) {
    let policy = if system_policy.trim().is_empty() {
        render::MEMORY_USE_POLICY.to_string()
    } else {
        format!("{}\n\n{}", system_policy.trim(), render::MEMORY_USE_POLICY)
    };
    (
        CompletionInput::Message {
            role: "system".into(),
            content: policy,
        },
        render::FinalUserMessage::new(current_input, today),
    )
}

impl Layout<'_> {
    fn into_messages(self) -> Vec<CompletionInput> {
        let mut messages = Vec::with_capacity(self.recent.len() + 2);
        messages.push(self.policy);
        messages.extend(self.recent.into_iter().map(|(_, message)| message));
        messages.push(self.last.render());
        messages
    }
}

/// Label of a prepared optional memory item among the evidence.
const SAVED_MEMORY_LABEL: &str = "Saved memory with original evidence";

/// The id of one prepared memory item.
///
/// Prepared items arrive as the JSON object the prompt carries, `memory_id`
/// included; reading the id from that object is reading the item, not parsing
/// rendered prose.
fn prepared_memory_id(text: &str) -> Option<String> {
    serde_json::from_str::<serde_json::Value>(text)
        .ok()?
        .get("memory_id")?
        .as_str()
        .map(str::to_owned)
}

/// Per-message provider framing, in tokens, unified with
/// [`TEMPLATE_TOKENS_PER_MESSAGE`].
pub const MESSAGE_FRAMING_TOKENS: usize = TEMPLATE_TOKENS_PER_MESSAGE;

/// Test-only token counter that estimates ~1.3 tokens per whitespace-separated
/// word. Restricted to `#[cfg(test)]` because whitespace splitting undercounts
/// CJK, code, and dense JSON; production callers must use `LLMPort::count_tokens`.
#[cfg(test)]
pub fn estimating_counter() -> TokenCounter {
    std::sync::Arc::new(|text: &str| {
        let words = text.split_whitespace().count();
        (words as f64 * 1.3) as usize
    })
}

/// Re-exported for callers that need to name the error type directly.
pub type AssembleError = AppError;

#[cfg(test)]
mod tests;
