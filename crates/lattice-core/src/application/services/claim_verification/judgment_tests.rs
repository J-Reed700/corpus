#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use crate::application::ports::{ModelCapabilities as _, TokenCounting as _};

use super::classes_tests::{checker, Reply, Scripted};
use super::*;
use crate::application::ports::llm_port::CompletionResponse;
use crate::shared::error::AppError;
use async_trait::async_trait;

fn evidence() -> ClaimEvidence {
    ClaimEvidence {
        text: "Rust has a borrow checker.".into(),
        quote: None,
    }
}

/// A model whose every call fails the same way.
struct Failing(fn() -> AppError);

#[async_trait]
impl crate::application::ports::CompletionPort for Failing {
    async fn complete(&self, _request: &CompletionRequest) -> Result<CompletionResponse> {
        Err((self.0)())
    }

    async fn is_ready(&self) -> Result<bool> {
        Ok(true)
    }
}

impl crate::application::ports::ModelCapabilities for Failing {
    fn model_name(&self) -> &str {
        "failing"
    }

    fn max_context_tokens(&self) -> usize {
        8_192
    }

    fn enforces(
        &self,
        _schema: &crate::application::services::model_contract::shape::Schema,
    ) -> bool {
        false
    }
}

impl crate::application::ports::TokenCounting for Failing {}

impl crate::application::ports::BackendTelemetry for Failing {}

impl crate::application::ports::PromptCacheControl for Failing {}

#[tokio::test]
async fn a_chat_judge_reply_that_cannot_be_read_gets_one_correction() {
    let llm = Scripted::new(vec![
        Reply::Text("I would rather not say.".into()),
        Reply::Text("supported\nReason: The passage says so.\nSource quote: none".into()),
    ]);
    let judgment = checker(&llm, CheckPolicy::Chat)
        .check("Rust has a borrow checker.", &evidence())
        .await;
    assert!(matches!(judgment, ClaimJudgment::Judged(_)), "{judgment:?}");
    assert_eq!(llm.sent().len(), 2);
}

/// Evidence cut to the room a check reports is sent and judged, not refused for its size.
#[tokio::test]
async fn evidence_that_fills_the_room_is_judged() {
    let claim = "Rust has a borrow checker.";
    let llm = Scripted::new(vec![Reply::Text(
        "supported\nReason: The passage says so.\nSource quote: none".into(),
    )]);
    let checker = checker(&llm, CheckPolicy::Chat);
    let room = checker.evidence_room_tokens(claim);
    let words = (1..)
        .take_while(|&words| llm.count_tokens(&"word ".repeat(words)) <= room)
        .last()
        .unwrap();
    let evidence = ClaimEvidence {
        text: "word ".repeat(words),
        quote: None,
    };
    let judgment = checker.check(claim, &evidence).await;
    assert!(matches!(judgment, ClaimJudgment::Judged(_)), "{judgment:?}");
}

#[tokio::test]
async fn a_misconfigured_judge_call_fails_the_check() {
    let llm = Failing(|| AppError::InvalidConfig("no model is set".into()));
    let judgment = ClaimChecker::new(
        &llm,
        SamplingOverride::deterministic(),
        512,
        CheckPolicy::Chat,
    )
    .check("Rust has a borrow checker.", &evidence())
    .await;
    assert!(matches!(judgment, ClaimJudgment::Failed(_)), "{judgment:?}");
}

#[tokio::test]
async fn an_unreadable_batch_reply_is_asked_again_for_each_claim_alone() {
    let claims = vec![
        LocatedClaim {
            claim: "The harbour bell rings twice at noon.".into(),
            passages: vec!["The bell rings twice at noon.".into()],
        },
        LocatedClaim {
            claim: "The kiln is fired at dawn.".into(),
            passages: vec!["The kiln hours are not listed.".into()],
        },
    ];
    let entry = |of: &str, source: &str, verdict: &str| {
        serde_json::json!({"entries": [{
            "of": of,
            "reason": "The passage decides this.",
            "source": source,
            "verdict": verdict,
        }]})
        .to_string()
    };
    let llm = Scripted::new(vec![
        Reply::Text("not json".into()),
        Reply::Text(entry("c1", "p1", "supported")),
        Reply::Text(entry("c2", "none", "unsupported")),
    ]);
    let answered = checker(&llm, CheckPolicy::Strict)
        .check_batch_without_deadline(&claims, &|_| Ok(()), &|_| Ok(()))
        .await
        .unwrap();
    assert!(
        answered
            .judgments
            .iter()
            .all(|judgment| matches!(judgment, ClaimJudgment::Judged(_))),
        "{:?}",
        answered.judgments
    );
    assert_eq!(llm.sent().len(), 3);
}

#[tokio::test]
async fn a_cancelled_judge_call_fails_the_check() {
    let llm = Failing(|| AppError::Cancelled("The check was cancelled.".into()));
    let judgment = ClaimChecker::new(
        &llm,
        SamplingOverride::deterministic(),
        512,
        CheckPolicy::Chat,
    )
    .check("Rust has a borrow checker.", &evidence())
    .await;
    assert!(matches!(judgment, ClaimJudgment::Failed(_)), "{judgment:?}");
}

#[tokio::test]
async fn logprob_text_disagreement_marks_outcome_uncertain_without_overriding_text() {
    let llm = Scripted::new(vec![Reply::WithLogprobs(
        "supported\nReason: The passage says so.\nSource quote: Rust has a borrow checker.".into(),
        vec![
            ("contr".into(), (0.85f32).ln()),
            ("supp".into(), (0.15f32).ln()),
        ],
    )]);
    let judgment = checker(&llm, CheckPolicy::Chat)
        .check("Rust has a borrow checker.", &evidence())
        .await;
    let ClaimJudgment::Judged(outcome) = judgment else {
        panic!("expected judged outcome, got {judgment:?}");
    };
    assert_eq!(outcome.verdict, ClaimVerdict::Supported);
    assert!(
        outcome.uncertain,
        "disagreement must mark outcome uncertain"
    );
}

#[tokio::test]
async fn an_unfound_quote_leaves_a_supported_verdict_uncertain_and_unquoted() {
    let llm = Scripted::new(vec![Reply::Text(
        "supported\nReason: The passage says so.\nSource quote: This fabricated sentence is nowhere in the passage."
            .into(),
    )]);
    let ev = ClaimEvidence {
        text: "Rust has a borrow checker.".into(),
        quote: Some("Rust has a borrow checker.".into()),
    };
    let judgment = checker(&llm, CheckPolicy::Chat)
        .check("Rust has a borrow checker.", &ev)
        .await;
    let ClaimJudgment::Judged(outcome) = judgment else {
        panic!("expected judged outcome, got {judgment:?}");
    };
    assert_eq!(outcome.verdict, ClaimVerdict::Supported);
    assert!(outcome.uncertain);
    assert_eq!(outcome.quote, None);
    assert_eq!(outcome.reason.as_deref(), Some(QUOTE_NOT_FOUND_REASON));
}

#[tokio::test]
async fn strict_claim_check_reserves_answer_room_and_refuses_oversized_prompt() {
    let llm = Scripted::new(vec![]);
    let strict =
        ClaimChecker::for_policy(&llm, SamplingOverride::deterministic(), CheckPolicy::Strict);
    let room = strict.evidence_room_tokens("Rust has a borrow checker.");
    // Window is 8_192; reserving ANSWER_ROOM_TOKENS (1_200) + margin + prompts
    // must keep evidence room well below window - ANSWER_ROOM_TOKENS.
    assert!(
        room < llm.max_context_tokens() - ANSWER_ROOM_TOKENS,
        "strict evidence room {room} must reserve ANSWER_ROOM_TOKENS ({ANSWER_ROOM_TOKENS})"
    );
    // A prompt that fills the window past ANSWER_ROOM_TOKENS must fail with
    // PromptExceedsWindow rather than being sent with 1 output token left.
    let huge_passage = "word ".repeat(room + ANSWER_ROOM_TOKENS);
    let err = strict
        .check_passages_or_size_refusal("Rust has a borrow checker.", &[huge_passage])
        .await
        .unwrap_err();
    assert!(
        matches!(err, AppError::PromptExceedsWindow { .. }),
        "expected PromptExceedsWindow, got {err:?}"
    );
    assert!(llm.sent().is_empty());
}

#[test]
fn reasoned_parser_allows_lowercase_reason_in_prose_and_trailing_punctuation_on_passage() {
    let passages = vec!["The mill closed in 1887.".to_string()];
    let reply = "Reason: The passage states the reason: low water flow halted the mill in 1887.\nSource passage: [passage-0].\nVerdict: supported.";
    let outcome = reading::read_reasoned(reply, &passages).unwrap();
    assert_eq!(outcome.verdict, ClaimVerdict::Supported);
    assert_eq!(outcome.quote.as_deref(), Some("The mill closed in 1887."));
}
