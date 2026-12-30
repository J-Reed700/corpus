use super::*;
use crate::conversation::chat::reply_text::markers;
use crate::conversation::chat::ChatEventSink;
use crate::conversation::chat::ChatStreamEventDto;
use sourcework_core::application::ports::llm_port::CompletionRequest;
use sourcework_core::application::services::model_contract::kept::TurnNames;
use std::sync::Arc;

/// A model whose first attempt stops inside what could be a written call
/// marker, and whose retry answers in full.
struct RetriesOnce;

#[async_trait::async_trait]
impl sourcework_core::application::ports::CompletionPort for RetriesOnce {
    async fn complete(&self, _request: &CompletionRequest) -> Result<CompletionResponse> {
        Ok(CompletionResponse::from_text("unused"))
    }

    async fn complete_with_reasoning_progress(
        &self,
        _request: &CompletionRequest,
        on_text: &(dyn Fn(String) -> Result<()> + Send + Sync),
        _on_reasoning: &(dyn Fn(String) -> Result<()> + Send + Sync),
        on_retry: &(dyn Fn(usize) -> Result<()> + Send + Sync),
    ) -> Result<CompletionResponse> {
        on_text("Hello <tool_c".to_owned())?;
        on_retry(1)?;
        on_text("all it takes.".to_owned())?;
        Ok(CompletionResponse::from_text("all it takes."))
    }

    async fn is_ready(&self) -> Result<bool> {
        Ok(true)
    }
}

impl sourcework_core::application::ports::ModelCapabilities for RetriesOnce {
    fn model_name(&self) -> &str {
        "retrying"
    }

    fn max_context_tokens(&self) -> usize {
        8192
    }

    fn enforces(
        &self,
        _schema: &sourcework_core::application::services::model_contract::shape::Schema,
    ) -> bool {
        false
    }
}

impl sourcework_core::application::ports::TokenCounting for RetriesOnce {}

impl sourcework_core::application::ports::BackendTelemetry for RetriesOnce {}

impl sourcework_core::application::ports::PromptCacheControl for RetriesOnce {}

#[tokio::test]
async fn a_retry_after_a_held_partial_call_marker_does_not_prepend_it_to_the_retried_text() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let captured = Arc::clone(&events);
    let sink: ChatEventSink = Arc::new(move |event: ChatStreamEventDto| {
        captured.lock().unwrap().push(event);
        Ok(())
    });
    let mut emitter = StreamEmitter::new(
        &sink,
        "conversation",
        "request",
        Arc::new(TurnNames::unstored()),
        markers(None),
    );
    let recorder = TurnRecorder::silent("conversation", "request");
    let mut request = Conversation::new(Vec::new());
    generate(
        &RetriesOnce,
        &mut request,
        &emitter,
        &recorder,
        &CancellationToken::new(),
        None,
        "Thinking",
        WrittenCalls::Cut,
    )
    .await
    .unwrap();
    let captured_events = events.lock().unwrap().clone();
    assert!(
        captured_events
            .iter()
            .any(|event| event.status.as_deref() == Some("retry_reset")),
        "mid-stream retry must emit a retry_reset event: {captured_events:?}"
    );
    // Replaying the stream with retry_reset clears attempt 1's partial text so
    // only attempt 2's reply appears (never "Hello all it takes." or "<tool_c").
    let mut replayed = String::new();
    for event in &captured_events {
        if event.status.as_deref() == Some("retry_reset") {
            replayed.clear();
        }
        if let Some(content) = event.content.as_deref() {
            replayed.push_str(content);
        }
    }
    assert_eq!(replayed, "all it takes.");
    assert_eq!(
        emitter.finish_cancelled().as_deref(),
        Some("all it takes."),
        "emitter.written must not retain attempt 1 partial text across retry"
    );
}

#[test]
fn reasoning_progress_streams_past_24k_chars_while_throttling_small_deltas() {
    let mut progress = ReasoningProgress::new();
    let chunk = "a".repeat(10_000);
    let first = progress.push(&chunk).expect("first chunk emits");
    assert_eq!(first.chars().count(), 10_000);

    // Sub-threshold delta immediately after an emit is batched, not emitted.
    assert!(progress.push("b").is_none());

    let second = progress.push(&chunk).expect("second large chunk emits");
    assert_eq!(second.chars().count(), 20_001);

    let third = progress
        .push(&chunk)
        .expect("third large chunk emits past 24k");
    assert_eq!(third.chars().count(), 30_001);
    assert_eq!(progress.text().map(|t| t.chars().count()), Some(30_001));
}

#[test]
fn reasoning_progress_coalesces_long_traces_to_linear_ipc_volume() {
    let mut progress = ReasoningProgress::new();
    let chunk = "x".repeat(160);
    let mut emits = 0usize;
    let mut total_emitted_chars = 0usize;

    for _ in 0..200 {
        if let Some(snapshot) = progress.push(&chunk) {
            emits += 1;
            total_emitted_chars += snapshot.chars().count();
        }
    }

    // Full 32K trace is retained losslessly for finalization.
    assert_eq!(progress.text().map(|t| t.chars().count()), Some(32_000));
    // Constant 160-char emits would send 200 snapshots totaling 3.2M chars;
    // geometric stride scaling keeps volume linear (< 10x trace length).
    assert!(emits < 50, "expected logarithmic emit count, got {emits}");
    assert!(
        total_emitted_chars < 32_000 * 10,
        "expected O(R) IPC volume, got {total_emitted_chars} chars"
    );
}
