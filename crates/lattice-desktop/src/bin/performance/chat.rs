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
use lattice::features::conversation::chat::headless::run_headless_turn;
use lattice::features::conversation::chat::ports::ChatRuntime;
use lattice::features::conversation::chat::{ChatEventSink, ChatStreamEventDto, ToolPreferences};
use lattice_core::application::contracts::settings::LLMProvider;
use lattice_core::application::ports::SettingsRepositoryPort;
use lattice_core::shared::http::loopback_client_builder;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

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

/// The requests made since they were last read.
#[derive(Default, Serialize, Deserialize)]
struct Asked {
    /// The length of each request for an answer, in bytes of JSON.
    answers: Vec<usize>,
    /// The same for every other request.
    others: Vec<usize>,
}

type Log = Arc<Mutex<Asked>>;

/// The routes of a llama.cpp server that a chat turn uses, and `/asked`, which
/// hands over the requests seen so far.
pub fn routes() -> Router {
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
        .with_state(Log::default())
}

async fn complete(State(log): State<Log>, body: String) -> Response {
    let request: Value = serde_json::from_str(&body).unwrap_or_default();
    let structured = request.get("response_format").is_some();
    {
        let mut asked = log.lock();
        if !structured && body.contains(QUESTION) {
            asked.answers.push(body.len());
        } else {
            asked.others.push(body.len());
        }
    }
    if !structured {
        streamed((0..ANSWER_WORDS).map(|word| format!("word{word} ")))
    } else if body.contains("\"transitions\"") {
        // What to remember of a turn: nothing. Anything the app can't read
        // would be asked again with every later turn.
        streamed([json!({ "add": [], "transitions": [] }).to_string()])
    } else {
        // Refused, so a new kind of request is noticed and given an answer here.
        let reason = "the stand-in has no answer of this form";
        (StatusCode::BAD_REQUEST, reason).into_response()
    }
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
    let asked = || async {
        let response = client.get(format!("{endpoint}/asked")).send().await?;
        response.json::<Asked>().await
    };

    // The first question starts the conversation, as it does in the app.
    let mut conversation = None;
    let mut first_words = Vec::new();
    let mut whole = Vec::new();
    let mut stages: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
    let mut answers = Vec::new();
    let mut others = Vec::new();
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
        let named = [
            ("open_conversation", times.conversation_init_ms),
            ("read_history", times.context_build_ms),
            ("find_passages", times.retrieval_pipeline_ms),
            ("write_prompt", times.prompt_build_ms),
            ("save_question", times.persist_user_message_ms),
            ("offer_tools", times.tool_prep_ms),
            ("generate", times.generation_ms),
            ("save_answer", times.finalize_persistence_ms),
        ];
        let known: u64 = named.iter().map(|(_, milliseconds)| milliseconds).sum();
        let rest = ("everything_else", times.total_ms.saturating_sub(known));
        for (stage, milliseconds) in named.into_iter().chain([rest]) {
            stages.entry(stage).or_default().push(milliseconds as f64);
        }
        if turn == 0 {
            report.took("chat_first_turn_first_words", &heard);
        }
        first_words.push(heard);
        whole.push(took);

        // The next question waits until the work after this answer is done, so
        // no turn is timed against the one before it.
        let mut requests = asked().await?;
        loop {
            tokio::time::sleep(QUIET).await;
            let more = asked().await?;
            if more.answers.is_empty() && more.others.is_empty() {
                break;
            }
            requests.answers.extend(more.answers);
            requests.others.extend(more.others);
        }
        answers.push(requests.answers);
        others.push(requests.others);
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
    Ok(())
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
