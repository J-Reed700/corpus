//! Chat turns against a stand-in for the chat model that answers at once.
//!
//! What is timed is therefore the app's own share of a turn: opening the
//! conversation, searching the library, writing the prompt and saving the
//! answer. A real model adds its own time to every request, and more the longer
//! the request is, so those are counted and measured as well.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::http::header::CONTENT_TYPE;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sourcework::features::conversation::chat::headless::run_headless_turn;
use sourcework::features::conversation::chat::ports::ChatRuntime;
use sourcework::features::conversation::chat::{
    ChatEventSink, ChatStreamEventDto, ConversationFlowTimingMetrics, RetrievalSubTimingMetrics,
    ToolPreferences,
};
use sourcework_core::application::contracts::settings::LLMProvider;
use sourcework_core::application::ports::SettingsRepositoryPort;
use sourcework_core::shared::http::loopback_client_builder;

use crate::gauge::{Report, Stopwatch, Took};
use crate::{corpus, Res};

const MODEL: &str = "stand-in-chat";
/// What a local model is commonly given; it bounds how much of the library and
/// of the conversation one request may carry.
const WINDOW_TOKENS: u32 = 32_768;
/// How every question starts, which tells the request that answers it from the
/// others a turn makes.
const QUESTION: &str = "What do my notes say about";
const ANSWER_WORDS: usize = 120;
/// How long nothing may be asked before a turn's work after the answer counts
/// as finished.
const QUIET: Duration = Duration::from_millis(100);
/// When to give up waiting for that. The stand-in answers at once, so work that
/// is still asking by now is asking without end, and the run would never finish.
const NEVER_QUIET: Duration = Duration::from_secs(60);

/// The requests made since they were last read.
#[derive(Default, PartialEq, Serialize, Deserialize)]
pub struct Asked {
    /// The length of each request for an answer, in bytes of JSON.
    answers: Vec<usize>,
    /// The same for every other request to the chat model.
    others: Vec<usize>,
    /// How many requests went to the embedding model.
    pub embeddings: usize,
    /// The forms of answer that were asked for and that [`complete`] can't give.
    refused: Vec<String>,
}

impl Asked {
    fn extend(&mut self, more: Self) {
        self.answers.extend(more.answers);
        self.others.extend(more.others);
        self.embeddings += more.embeddings;
        self.refused.extend(more.refused);
    }
}

pub type Log = Arc<Mutex<Asked>>;

/// The routes of a llama.cpp server that a chat turn uses, and `/asked`, which
/// hands over the requests in `log`.
pub fn routes(log: Log) -> Router {
    Router::new()
        .route(
            "/props",
            get(|| async {
                Json(json!({
                    "total_slots": 1,
                    "default_generation_settings": { "n_ctx": WINDOW_TOKENS },
                }))
            }),
        )
        .route(
            "/v1/models",
            get(|| async {
                Json(json!({ "object": "list", "data": [{ "id": MODEL, "object": "model" }] }))
            }),
        )
        .route("/v1/chat/completions", post(complete))
        .route(
            "/asked",
            get(|State(log): State<Log>| async move { Json(std::mem::take(&mut *log.lock())) }),
        )
        .with_state(log)
}

async fn complete(State(log): State<Log>, body: String) -> Response {
    let request: Value = serde_json::from_str(&body).unwrap_or_default();
    let form = request.get("response_format");
    let structured = form.is_some();
    {
        let mut asked = log.lock();
        if !structured && body.contains(QUESTION) {
            asked.answers.push(body.len());
        } else {
            asked.others.push(body.len());
        }
    }
    let Some(form) = form else {
        return streamed((0..ANSWER_WORDS).map(|word| format!("word{word} ")));
    };
    let answer = if body.contains("\"transitions\"") {
        // What to remember of a turn: nothing. Anything the app can't read
        // would be asked again with every later turn.
        json!({ "add": [], "transitions": [] })
    } else if body.contains("update_working_summary") {
        // The older turns of a long conversation, summed up in one more line:
        // the app turns an empty summary down.
        let line = json!({ "after": "start", "with": "One more question was answered." });
        json!({ "replace": [], "insert": [line], "remove": [], "move": [] })
    } else {
        // The app carries on after a refusal, so it is `settled` that finds
        // this in the log and stops the run.
        let name = form.pointer("/json_schema/name").and_then(Value::as_str);
        let name = name.map_or_else(|| form.to_string(), str::to_owned);
        log.lock().refused.push(name);
        let reason = "the stand-in has no answer of this form";
        return (StatusCode::BAD_REQUEST, reason).into_response();
    };
    streamed([answer.to_string()])
}

/// A finished answer as the server streams it, all sent at once.
fn streamed(pieces: impl IntoIterator<Item = String>) -> Response {
    let part = |delta: Value, finish: Value| {
        let part = json!({
            "id": "stand-in",
            "object": "chat.completion.chunk",
            "model": MODEL,
            "choices": [{ "index": 0, "delta": delta, "finish_reason": finish }],
        });
        format!("data: {part}\n\n")
    };
    let mut body: String = pieces
        .into_iter()
        .map(|text| part(json!({ "content": text }), Value::Null))
        .collect();
    body.push_str(&part(json!({}), json!("stop")));
    body.push_str("data: [DONE]\n\n");
    ([(CONTENT_TYPE, "text/event-stream")], body).into_response()
}

/// Points the app at the stand-in. Its answers cite nothing, so the check that
/// runs after a real one has nothing to work on and is switched off.
pub async fn choose_model(repository: &dyn SettingsRepositoryPort, endpoint: &str) -> Res<()> {
    let mut settings = repository.get_all().await?;
    settings.llm.provider = LLMProvider::Llamacpp;
    settings.llm.model = MODEL.to_owned();
    settings.llm.llama_cpp.url = endpoint.to_owned();
    settings.llm.llama_cpp.model = MODEL.to_owned();
    settings.llm.verification.enabled = false;
    repository.save_all(&settings).await?;
    Ok(())
}

/// Holds one conversation of `turns` questions about the library.
pub async fn measure(
    runtime: &dyn ChatRuntime,
    endpoint: &str,
    turns: usize,
    report: &mut Report,
) -> Res<()> {
    let client = loopback_client_builder().build()?;
    // The log also holds what opening the library and searching it asked for.
    settled(&client, endpoint).await?;

    // The first question starts the conversation, as it does in the app.
    let mut conversation = None;
    let mut first_words = Vec::new();
    let mut whole = Vec::new();
    let mut stages: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
    let mut answers = Vec::new();
    let mut others = Vec::new();
    let mut embeddings = Vec::new();
    for turn in 0..turns {
        // Far from the positions the searches use, so none is in a cache.
        let question = format!("{QUESTION} {}?", corpus::query(1_000_000 + turn));
        let watch = Stopwatch::start();
        let (heard, sink) = first_words_of(watch);
        let answer = run_headless_turn(
            runtime,
            conversation.take(),
            question,
            ToolPreferences {
                knowledge_base: true,
                ..ToolPreferences::default()
            },
            sink,
        )
        .await?;
        let took = watch.read();
        conversation = Some(answer.conversation_id);
        let heard = heard
            .lock()
            .take()
            .ok_or("a turn ended without streaming any words")?;
        if answer.sources.is_empty() {
            return Err("a turn found no passages, so it measures no search".into());
        }
        let times = answer
            .timing_metrics
            .ok_or("a turn did not report how long its stages took")?;
        for (stage, milliseconds) in stages_of(&times) {
            stages.entry(stage).or_default().push(milliseconds as f64);
        }
        if turn == 0 {
            report.took("chat_first_turn_first_words", &heard);
        }
        first_words.push(heard);
        whole.push(took);

        // The next question waits until the work after this answer is done, so
        // no turn is timed against the one before it.
        let asked = settled(&client, endpoint).await?;
        answers.push(asked.answers);
        others.push(asked.others);
        embeddings.push(asked.embeddings as f64);
    }

    report.repeated("chat_first_words", &first_words);
    report.repeated("chat_turn", &whole);
    for (stage, took) in stages {
        report.middle(&format!("chat_{stage}_ms"), took);
    }
    let count = |asked: &[Vec<usize>]| asked.iter().map(|turn| turn.len() as f64).collect();
    let kibibytes = |asked: &[Vec<usize>]| {
        let turn = |turn: &Vec<usize>| turn.iter().sum::<usize>() as f64 / 1024.0;
        asked.iter().map(turn).collect()
    };
    report.middle("chat_answer_requests", count(&answers));
    report.middle("chat_answer_requests_kib", kibibytes(&answers));
    report.middle("chat_other_requests", count(&others));
    report.middle("chat_other_requests_kib", kibibytes(&others));
    report.middle("chat_embedding_requests", embeddings);
    Ok(())
}

/// Waits until nothing has been asked for [`QUIET`] and gives everything that
/// was. Fails when the stand-in had to refuse any of it.
async fn settled(client: &reqwest::Client, endpoint: &str) -> Res<Asked> {
    let hand_over = || async {
        let response = client.get(format!("{endpoint}/asked")).send().await?;
        response.json::<Asked>().await
    };
    let quiet = async {
        let mut asked = hand_over().await?;
        loop {
            tokio::time::sleep(QUIET).await;
            let more = hand_over().await?;
            if more == Asked::default() {
                return Ok::<_, reqwest::Error>(asked);
            }
            asked.extend(more);
        }
    };
    let asked = tokio::time::timeout(NEVER_QUIET, quiet)
        .await
        .map_err(|_| format!("the app was still asking the models after {NEVER_QUIET:?}"))??;
    if let Some(form) = asked.refused.first() {
        return Err(format!("the stand-in has no answer of the form {form}; give it one").into());
    }
    Ok(asked)
}

/// How long each stage of a turn took, and what none of them covers.
fn stages_of(times: &ConversationFlowTimingMetrics) -> Vec<(&'static str, u64)> {
    // Every field is named, so a stage added to the app has to be added here.
    let ConversationFlowTimingMetrics {
        validate_request_ms,
        load_llm_ms,
        conversation_init_ms,
        settings_load_ms,
        context_build_ms,
        router_ms,
        retrieval_pipeline_ms,
        ref retrieval_subtimings,
        prompt_build_ms,
        persist_user_message_ms,
        tool_prep_ms,
        memory_plan_ms,
        generation_ms,
        generation_subtimings: _,
        verification_ms,
        finalize_persistence_ms,
        total_ms,
    } = *times;
    let mut stages = vec![
        ("check_question", validate_request_ms),
        ("open_conversation", conversation_init_ms),
        ("choose_model", load_llm_ms),
        ("read_settings", settings_load_ms),
        ("read_history", context_build_ms),
        ("choose_sources", router_ms),
        ("find_passages", retrieval_pipeline_ms),
        ("write_prompt", prompt_build_ms),
        ("save_question", persist_user_message_ms),
        ("offer_tools", tool_prep_ms),
        ("plan_memory", memory_plan_ms),
        ("generate", generation_ms),
        ("check_answer", verification_ms),
        ("save_answer", finalize_persistence_ms),
    ];
    let known: u64 = stages.iter().map(|(_, milliseconds)| milliseconds).sum();
    stages.push(("everything_else", total_ms.saturating_sub(known)));
    if let Some(parts) = retrieval_subtimings {
        stages.extend(parts_of_finding_passages(parts, retrieval_pipeline_ms));
    }
    stages
}

/// Where the time of `find_passages`, `whole` milliseconds, went. A second
/// search ranks its passages again, which counts for both of those parts.
fn parts_of_finding_passages(
    times: &RetrievalSubTimingMetrics,
    whole: u64,
) -> Vec<(&'static str, u64)> {
    let mut parts = vec![
        ("find_passages_plan", times.kb_hyde_interpretation_ms),
        ("find_passages_search", times.kb_search_plan_ms),
        ("find_passages_rank", times.kb_rerank_ms),
        ("find_passages_judge", times.kb_sufficiency_ms),
        ("find_passages_search_again", times.kb_corrective_retry_ms),
        ("find_passages_cite", times.kb_build_sources_ms),
        (
            "find_passages_save_references",
            times.kb_persist_references_ms,
        ),
    ];
    let known: u64 = parts.iter().map(|(_, milliseconds)| milliseconds).sum();
    parts.push(("find_passages_rest", whole.saturating_sub(known)));
    parts
}

/// A sink that keeps when the first words of an answer reached it.
fn first_words_of(watch: Stopwatch) -> (Arc<Mutex<Option<Took>>>, ChatEventSink) {
    let heard = Arc::new(Mutex::new(None));
    let kept = Arc::clone(&heard);
    let sink: ChatEventSink = Arc::new(move |event: ChatStreamEventDto| {
        if event.content.is_some_and(|words| !words.is_empty()) {
            kept.lock().get_or_insert_with(|| watch.read());
        }
        Ok(())
    });
    (heard, sink)
}
