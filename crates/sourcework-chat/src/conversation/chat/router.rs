use serde::{Deserialize, Serialize};
use sourcework_core::application::contracts::settings::RouterSettingsDto;
use sourcework_core::application::ports::llm_port::{InferencePriority, SamplingOverride};
use sourcework_core::application::ports::LLMPort;
use sourcework_core::application::services::grounded_generation::CallOptions;
use sourcework_core::application::services::model_contract::ask::{
    ask_once, Alone, Answered, Plain, Says, Settled,
};
use sourcework_core::application::services::model_contract::shape::{
    Authored, Fields, Form, Value, Vocabulary,
};
use sourcework_core::application::services::model_contract::shown::{
    Internal, Scope, Showing, Told,
};
use sourcework_core::application::services::model_contract::{Contract, ContractId};
use sourcework_core::shared::error::Result;
use sourcework_core::shared::text::trimmed_non_empty;
use std::sync::Arc;
use tokio::time::{timeout, Duration};
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

const CLARIFY_NO_RECENT_DOCUMENT_PROMPT: &str =
    "I don't see a recent linked document yet. Do you want me to search your documents, or answer this generally?";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RouterAction {
    UseLastDocument,
    NewSearch,
    Clarify,
}

impl Vocabulary for RouterAction {
    const WORDS: &'static [(&'static str, Self)] = &[
        ("use_last_document", Self::UseLastDocument),
        ("new_search", Self::NewSearch),
        ("clarify", Self::Clarify),
    ];
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RouterDecision {
    pub action: RouterAction,
    pub confidence: f32,
    /// The routing prompt asks for `clarify_question`.
    #[serde(default, alias = "clarify_question")]
    pub clarify_question: Option<String>,
    #[serde(default)]
    pub rationale: Option<String>,
}

impl Authored for RouterDecision {
    fn form() -> Form {
        Form::new()
            .word::<RouterAction>("action")
            .real("confidence")
            .text("clarify_question")
            .text("rationale")
    }

    fn read(fields: &mut Fields<'_, '_>) -> Option<Self> {
        let clarify = fields
            .text("clarify_question")
            .or_else(|| fields.text("clarifyQuestion"));
        Some(Self {
            action: fields.word("action")?,
            confidence: fields.real("confidence")?,
            clarify_question: trimmed_non_empty(clarify),
            rationale: trimmed_non_empty(fields.text("rationale")),
        })
    }
}

impl RouterDecision {
    pub fn fallback(_input: &RouterInput, _settings: &RouterSettingsDto) -> Self {
        Self {
            action: RouterAction::NewSearch,
            confidence: 0.0,
            clarify_question: None,
            rationale: Some("fallback".to_string()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RouterPrompt {
    prompt: Told<String>,
    max_tokens: Internal<usize>,
}

struct RouterCall;

impl Contract for RouterCall {
    const ID: ContractId = ContractId::new("chat-router");
    type Input = RouterPrompt;
}

impl Answered for RouterCall {
    type Answer = Value<RouterDecision>;
    const ALONE: Alone = Alone::Pending;

    fn says(input: &RouterPrompt, _showing: &mut Showing<'_>) -> Result<Says> {
        let mut says = Says::new("", &input.prompt.0);
        says.output_tokens = *input.max_tokens.value();
        Ok(says)
    }
}

fn sanitize_confidence(confidence: f32) -> f32 {
    if confidence.is_finite() {
        confidence.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// What an answer the router is unsure of does. Going back to the last
/// document on a guess is asked about first; a fresh search loses nothing, so
/// it goes ahead.
pub(crate) fn settle_unsure(
    action: RouterAction,
    confidence: f32,
    ambiguity_threshold: f32,
) -> RouterAction {
    let confidence = sanitize_confidence(confidence);
    if action == RouterAction::UseLastDocument && confidence < ambiguity_threshold {
        RouterAction::Clarify
    } else {
        action
    }
}

#[derive(Debug, Clone)]
pub struct RouterInput {
    pub query: String,
    pub has_recent_document: bool,
    pub recent_document_title: Option<String>,
}

pub struct RouterService {
    llm: Arc<dyn LLMPort>,
    settings: RouterSettingsDto,
    cancel: Option<CancellationToken>,
}

impl RouterService {
    pub fn new(llm: Arc<dyn LLMPort>, settings: RouterSettingsDto) -> Self {
        Self {
            llm,
            settings,
            cancel: None,
        }
    }

    /// Stop the routing call when the turn is stopped.
    pub fn with_cancellation(mut self, cancel: CancellationToken) -> Self {
        self.cancel = Some(cancel);
        self
    }

    pub async fn route(&self, input: RouterInput) -> RouterDecision {
        if !self.settings.enabled {
            return RouterDecision::fallback(&input, &self.settings);
        }

        let prompt = render_router_prompt(&self.settings.prompt_template, &input);
        let timeout_ms = self.settings.timeout_ms.max(1);
        let call_input = RouterPrompt {
            prompt: Told(prompt),
            max_tokens: Internal::of(self.settings.max_tokens.max(1) as usize),
        };
        let temperature = if self.settings.temperature.is_finite() {
            self.settings.temperature.max(0.0)
        } else {
            0.0
        };
        let options = CallOptions {
            sampling: Some(SamplingOverride {
                temperature: Some(temperature),
                ..Default::default()
            }),
            priority: InferencePriority::Interactive,
            cancel: self.cancel.clone(),
            no_time_limit: true,
            ..Default::default()
        };

        // Part of the turn the user is waiting on.
        let result = timeout(
            Duration::from_millis(timeout_ms),
            ask_once::<RouterCall>(
                self.llm.as_ref(),
                &Plain,
                &mut Scope::for_question(),
                &call_input,
                &options,
            ),
        )
        .await;

        match result {
            Ok(Ok(Settled::Answered(mut decision))) => {
                decision.confidence = sanitize_confidence(decision.confidence);

                if decision.action == RouterAction::UseLastDocument && !input.has_recent_document {
                    decision.action = RouterAction::NewSearch;
                }

                decision.action = settle_unsure(
                    decision.action,
                    decision.confidence,
                    self.settings.ambiguity_threshold,
                );

                if decision.action == RouterAction::Clarify && !input.has_recent_document {
                    decision.action = RouterAction::NewSearch;
                    decision.clarify_question = None;
                }

                if decision.action == RouterAction::Clarify {
                    let clarify = decision
                        .clarify_question
                        .clone()
                        .filter(|q| !q.trim().is_empty())
                        .unwrap_or_else(|| render_clarify_prompt(&self.settings, &input));
                    decision.clarify_question = Some(clarify);
                }

                info!(
                    action = ?decision.action,
                    confidence = decision.confidence,
                    "Router decision"
                );

                decision
            }
            Ok(Ok(Settled::Unanswered(_))) => {
                warn!("Router returned unparsable output, falling back");
                RouterDecision::fallback(&input, &self.settings)
            }
            Ok(Err(e)) => {
                warn!(error = %e, "Router LLM failed, falling back");
                RouterDecision::fallback(&input, &self.settings)
            }
            Err(_) => {
                warn!("Router timed out, falling back");
                RouterDecision::fallback(&input, &self.settings)
            }
        }
    }
}

fn render_router_prompt(template: &str, input: &RouterInput) -> String {
    let title = input.recent_document_title.as_deref().unwrap_or("");
    let has_recent = if input.has_recent_document {
        "true"
    } else {
        "false"
    };
    sourcework_core::shared::text::render_template_placeholders(
        template,
        &[
            ("{query}", input.query.trim()),
            ("{has_recent_document}", has_recent),
            ("{recent_document_title}", title),
            ("{recent_document_id}", title),
        ],
    )
}

fn render_clarify_prompt(settings: &RouterSettingsDto, input: &RouterInput) -> String {
    if !input.has_recent_document {
        return CLARIFY_NO_RECENT_DOCUMENT_PROMPT.to_string();
    }

    sourcework_core::shared::text::render_template_placeholders(
        &settings.clarify_prompt_template,
        &[(
            "{recent_document_title}",
            input
                .recent_document_title
                .as_deref()
                .unwrap_or("the recent document"),
        )],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use sourcework_core::application::ports::llm_port::{CompletionRequest, CompletionResponse};
    use std::sync::Mutex;

    struct RecordingRouterLlm {
        response: String,
        requests: Mutex<Vec<CompletionRequest>>,
    }

    impl RecordingRouterLlm {
        fn new(response: impl Into<String>) -> Arc<Self> {
            Arc::new(Self {
                response: response.into(),
                requests: Mutex::new(Vec::new()),
            })
        }
    }

    #[async_trait]
    impl sourcework_core::application::ports::CompletionPort for RecordingRouterLlm {
        async fn complete(&self, request: &CompletionRequest) -> Result<CompletionResponse> {
            self.requests.lock().unwrap().push(request.clone());
            Ok(CompletionResponse::from_text(self.response.clone()))
        }

        async fn is_ready(&self) -> Result<bool> {
            Ok(true)
        }
    }

    impl sourcework_core::application::ports::ModelCapabilities for RecordingRouterLlm {
        fn model_name(&self) -> &str {
            "router-test"
        }

        fn max_context_tokens(&self) -> usize {
            8_192
        }

        fn enforces(
            &self,
            _schema: &sourcework_core::application::services::model_contract::shape::Schema,
        ) -> bool {
            false
        }
    }

    impl sourcework_core::application::ports::TokenCounting for RecordingRouterLlm {
        fn count_tokens(&self, text: &str) -> usize {
            text.split_whitespace().count()
        }
    }

    impl sourcework_core::application::ports::BackendTelemetry for RecordingRouterLlm {}

    impl sourcework_core::application::ports::PromptCacheControl for RecordingRouterLlm {}

    #[test]
    fn clarify_prompt_without_recent_document_is_generic() {
        let settings = RouterSettingsDto::default();
        let input = RouterInput {
            query: "help".to_string(),
            has_recent_document: false,
            recent_document_title: None,
        };

        let prompt = render_clarify_prompt(&settings, &input);
        assert!(prompt.contains("I don't see a recent linked document"));
        assert!(!prompt.contains("previous document"));
    }

    #[test]
    fn clarify_prompt_with_recent_document_uses_template() {
        let settings = RouterSettingsDto::default();
        let input = RouterInput {
            query: "help".to_string(),
            has_recent_document: true,
            recent_document_title: Some("NDA.pdf".to_string()),
        };

        let prompt = render_clarify_prompt(&settings, &input);
        assert!(prompt.contains("NDA.pdf"));
    }

    #[test]
    fn render_router_prompt_does_not_re_expand_placeholders_inside_query() {
        let input = RouterInput {
            query: "Explain {recent_document_title} and {has_recent_document}".to_string(),
            has_recent_document: true,
            recent_document_title: Some("Secret.pdf".to_string()),
        };
        let prompt = render_router_prompt(
            "Query: {query}\nHasDoc: {has_recent_document}\nTitle: {recent_document_title}",
            &input,
        );
        assert_eq!(
            prompt,
            "Query: Explain {recent_document_title} and {has_recent_document}\nHasDoc: true\nTitle: Secret.pdf"
        );
    }

    #[tokio::test]
    async fn the_models_own_clarifying_question_is_kept_under_the_key_the_prompt_asks_for() {
        let llm = RecordingRouterLlm::new(
            r#"{"action":"clarify","confidence":0.4,"clarify_question":"Do you mean the NDA you opened?","rationale":"ambiguous"}"#,
        );
        let settings = RouterSettingsDto {
            enabled: true,
            ..RouterSettingsDto::default()
        };
        let decision = RouterService::new(llm, settings).route(tide_input()).await;
        assert_eq!(decision.action, RouterAction::Clarify);
        assert_eq!(
            decision.clarify_question.as_deref(),
            Some("Do you mean the NDA you opened?")
        );
    }

    #[tokio::test]
    async fn route_honors_configured_max_tokens_temperature_and_schema() {
        let llm = RecordingRouterLlm::new(
            r#"{"action":"use_last_document","confidence":0.9,"clarify_question":null,"rationale":"explicit reference"}"#,
        );
        let settings = RouterSettingsDto {
            enabled: true,
            max_tokens: 77,
            temperature: 0.15,
            ..RouterSettingsDto::default()
        };
        let decision = RouterService::new(llm.clone(), settings)
            .route(tide_input())
            .await;
        assert_eq!(decision.action, RouterAction::UseLastDocument);
        assert_eq!(decision.clarify_question, None);
        let sent = llm.requests.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].max_output_tokens(), Some(77));
        assert_eq!(
            sent[0].sampling.as_ref().and_then(|s| s.temperature),
            Some(0.15)
        );
        assert!(sent[0].schema().is_some());
    }

    #[test]
    fn non_finite_confidence_forces_safe_clarify() {
        assert_eq!(
            settle_unsure(RouterAction::UseLastDocument, f32::NAN, 0.62),
            RouterAction::Clarify
        );
        assert_eq!(
            settle_unsure(RouterAction::UseLastDocument, f32::INFINITY, 0.62),
            RouterAction::Clarify
        );
        assert_eq!(sanitize_confidence(f32::NAN), 0.0);
        assert_eq!(sanitize_confidence(f32::INFINITY), 0.0);
    }

    fn tide_input() -> RouterInput {
        RouterInput {
            query: "what next".to_string(),
            has_recent_document: true,
            recent_document_title: Some("Tide tables".to_string()),
        }
    }

    #[test]
    fn the_default_template_does_not_show_a_document_id() {
        let template = RouterSettingsDto::default().prompt_template;
        let prompt = render_router_prompt(&template, &tide_input());
        assert!(prompt.contains("Recent document title: Tide tables"));
        assert!(!prompt.contains("Recent document id"));
    }

    #[test]
    fn a_saved_template_with_the_id_placeholder_shows_the_title() {
        let prompt = render_router_prompt("Document: {recent_document_id}", &tide_input());
        assert_eq!(prompt, "Document: Tide tables");
    }
}
