use super::*;
use crate::conversation::chat::prompt_settings::normalize_prompt_settings;
use crate::conversation::chat::test_runtime::{FakeRuntime, Scripted};
use crate::conversation::chat::turn::assemble::PlannedRequest;
use crate::conversation::chat::turn::generate::generate_answer;
use crate::conversation::chat::turn::message::MessageFrame;
use sourcework_core::application::contracts::settings::LLMPromptSettingsDto;
use sourcework_core::application::ports::llm_port::CompletionResponse;
use sourcework_core::application::services::context_assembler::{
    ContextAssembler, ContextRequest, ModelCapacity, RecallDiagnostics,
};
use std::sync::Arc;

fn message(passages: u32) -> TurnMessage {
    TurnMessage::new(MessageFrame {
        prompt_settings: normalize_prompt_settings(LLMPromptSettingsDto::default()),
        question: "When does the contract renew?".into(),
        is_greeting: false,
        source: None,
        tangent_focus: None,
        flags: SearchFlags::from_preferences(None),
        deep_research_searches: None,
        web_search_error: None,
        kb_unavailable_reason: None,
        kb_attempted: true,
        sufficiency: None,
        document_tools_available: true,
    })
    .with_library(
        (1..=passages)
            .map(|n| {
                (
                    n,
                    format!("[s{n}] Document: d{n}.md\nContent: {}", "word ".repeat(200)),
                )
            })
            .collect(),
    )
}

fn plan(message: &TurnMessage, window: usize) -> ContextPlan {
    let wording = |kept: &[usize]| message.render_trusted_frame(kept);
    let every: Vec<usize> = (0..message.items()).collect();
    let input = wording(&every);
    ContextAssembler::new(Arc::new(|text: &str| text.len() / 4))
        .assemble(&ContextRequest {
            conversation_id: "c1",
            system_policy: "Answer from the library.",
            current_input: &input,
            input_for_evidence: Some(&wording),
            inline_evidence: None,
            tool_schema_tokens: 0,
            snapshot: None,
            recent: &[],
            recent_reaches_start: true,
            processed_through_sequence: 0,
            recalled: Vec::new(),
            retrieval: RecallDiagnostics::default(),
            recall_status: None,
            document_evidence: message.document_evidence(),
            today: chrono::NaiveDate::from_ymd_opt(2026, 12, 30).unwrap(),
            capacity: ModelCapacity::new("test-model", window),
        })
        .unwrap()
}

#[test]
fn a_first_read_shows_the_best_passages_and_how_to_ask_for_the_rest() {
    let message = message(120);
    let plan = plan(&message, 262_144);
    let first = shorter_request(&message, &plan).expect("120 passages are worth a first read");

    assert_eq!(
        first.documents,
        (0..FIRST_READ_DOCUMENTS).collect::<Vec<_>>()
    );
    assert_eq!(first.input.len(), plan.messages.len());
    let text = first.input.last().unwrap().text().into_owned();
    assert!(text.contains("[s40] ") && !text.contains("[s41] "));
    assert!(text.contains("closest 40 of the 120 found"), "{text}");
    assert!(text.contains(READ_ON));
    // The passages not shown are waiting, not lost to a full window.
    assert!(!text.contains("Context window:"));
    let whole = plan.messages.last().unwrap().text().into_owned();
    assert!(!whole.contains(READ_ON), "the whole request is unchanged");
}

#[test]
fn a_request_that_would_barely_shrink_is_sent_whole() {
    for passages in [0, 1, 40, 60] {
        let message = message(passages);
        let plan = plan(&message, 262_144);
        assert!(
            shorter_request(&message, &plan).is_none(),
            "{passages} passages"
        );
    }
}

/// What the window could not hold is not among what the first read says is
/// waiting: the whole request would not show it either.
#[test]
fn only_what_the_whole_request_carries_is_counted_as_waiting() {
    let message = message(2_000);
    let plan = plan(&message, 65_536);
    let carried = plan.kept_document_evidence_indices.len();
    assert!(carried > 80 && carried < 2_000, "{carried}");
    let first = shorter_request(&message, &plan).unwrap();
    let text = first.input.last().unwrap().text().into_owned();
    assert!(text.contains(&format!("closest 40 of the {carried} found")));
}

fn source(citation: u32) -> SourceDto {
    serde_json::from_value(serde_json::json!({
        "documentId": format!("d{citation}"),
        "chunkId": format!("c{citation}"),
        "content": "",
        "score": 0.9,
        "fileName": format!("d{citation}.md"),
        "filePath": format!("d{citation}.md"),
        "mimeType": "text/markdown",
        "category": "Text",
        "fileSizeBytes": 0,
        "modifiedAt": "",
        "citationId": citation,
    }))
    .unwrap()
}

/// Runs the generate stage over 120 passages with the model's `replies`.
async fn generated(id: &str, replies: Vec<&str>) -> Vec<u32> {
    let message = message(120);
    let plan = plan(&message, 262_144);
    let first_read = shorter_request(&message, &plan);
    assert!(first_read.is_some());
    let runtime = FakeRuntime::default();
    let turn = PreparedTurn::for_test(
        id,
        id,
        Scripted::new(replies.into_iter().map(CompletionResponse::from_text)),
        runtime.conversations.clone(),
        runtime.turn_cancellation.clone(),
    )
    .unwrap();
    let sources = (1..=120).map(source).collect();
    let prompt = RenderedPrompt {
        message: Some(message),
        ..RenderedPrompt::resumed(sources, None, None, Default::default())
    };
    let request = PlannedRequest {
        input: plan.messages,
        tools: Vec::new(),
        max_output_tokens: 512,
        input_budget: 200_000,
        memory_usage: None,
        summary_refold: None,
        first_read,
    };
    let sink: ChatEventSink = Arc::new(|_| Ok(()));
    let answer = generate_answer(
        &runtime,
        &turn,
        SearchFlags::from_preferences(None),
        prompt,
        request,
        None,
        &sink,
        &mut ConversationFlowTimingMetrics::default(),
    )
    .await
    .unwrap();
    assert_eq!(answer.response, "It renews in May.");
    answer
        .sources
        .iter()
        .filter_map(|source| source.citation_id)
        .collect()
}

#[tokio::test]
async fn an_answer_lists_only_the_sources_it_was_shown() {
    let shown = generated("first-read-sources", vec!["It renews in May."]).await;
    assert_eq!(shown, (1..=40).collect::<Vec<_>>());

    let all = generated("read-on-sources", vec![READ_ON, "It renews in May."]).await;
    assert_eq!(all, (1..=120).collect::<Vec<_>>());
}
