//! A stand-in for the embedding server: the same routes, with vectors made
//! from the text instead of by a model. What is measured is the app; a real
//! model's time depends on the machine and is the evals' business.
//!
//! It runs in the parent process, so none of its memory or work is counted
//! as the app's.

use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use axum::extract::{DefaultBodyLimit, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use sourcework::features::embedding::llama_cpp::{
    EmbeddingHeader, EmbeddingLaunch, EmbeddingServerStarter,
};
use sourcework::infrastructure::llama_server::RunningLlamaServer;

use crate::chat::Log;
use crate::Res;

/// The width of the app's default embedding model's vectors
/// (Qwen3-Embedding-0.6B), which sets the size of the index and of every
/// distance computed in it.
const DIMENSION: u32 = 1024;
const TRAINED_TOKENS: u32 = 32_768;
const ARCHITECTURE: &str = "qwen3";
/// llama.cpp's `LLAMA_POOLING_TYPE_LAST`, which that model uses.
const POOLING_LAST: u32 = 3;
const FILE_TYPE_F16: u32 = 1;

/// Serves until the runtime shuts down; gives its address.
pub async fn serve() -> Res<String> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let log = Log::default();
    let router = Router::new()
        .route("/health", get(|| async { Json(json!({"status": "ok"})) }))
        .route("/tokenize", post(tokenize))
        .route("/v1/embeddings", post(embed))
        .with_state(Arc::clone(&log))
        .merge(crate::chat::routes(log))
        // Loopback only, and the app chooses the batch size.
        .layer(DefaultBodyLimit::disable());
    // raw-spawn: answers for as long as the program runs
    tokio::spawn(async move { axum::serve(listener, router).await });
    Ok(format!("http://{address}"))
}

async fn tokenize(Json(request): Json<Value>) -> Json<Value> {
    let words = request
        .get("content")
        .and_then(Value::as_str)
        .map_or(0, |content| content.split_whitespace().count());
    // The made-up words are longer than English ones: two tokens each.
    Json(json!({ "tokens": vec![1u32; words * 2] }))
}

async fn embed(State(log): State<Log>, Json(request): Json<Value>) -> Json<Value> {
    log.lock().embeddings += 1;
    let data: Vec<Value> = request
        .get("input")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(index, text)| {
            json!({
                "index": index,
                "object": "embedding",
                "embedding": vector(text.as_str().unwrap_or_default()),
            })
        })
        .collect();
    Json(json!({
        "object": "list",
        "usage": { "prompt_tokens": 0, "total_tokens": 0 },
        "data": data,
    }))
}

/// A unit vector in which every word pushes every dimension one way or the
/// other, so texts that share words point the same way.
fn vector(text: &str) -> Vec<f32> {
    let mut sum = vec![0.0f32; DIMENSION as usize];
    for word in text.split_whitespace() {
        let mut state = word.bytes().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
        for value in &mut sum {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            *value += if state & 1 == 0 { 1.0 } else { -1.0 };
        }
    }
    let length = sum.iter().map(|value| value * value).sum::<f32>().sqrt();
    if length == 0.0 {
        return vec![1.0 / (DIMENSION as f32).sqrt(); DIMENSION as usize];
    }
    sum.iter().map(|value| value / length).collect()
}

/// Points the app at the stand-in in `endpoint`.
pub struct StandIn {
    pub endpoint: String,
}

#[async_trait]
impl EmbeddingServerStarter for StandIn {
    async fn header(&self, _gguf: &Path) -> Option<EmbeddingHeader> {
        Some(EmbeddingHeader {
            architecture: Some(ARCHITECTURE.to_owned()),
            trained_tokens: Some(TRAINED_TOKENS),
            dimension: Some(DIMENSION),
            pooling_type: Some(POOLING_LAST),
            file_type: Some(FILE_TYPE_F16),
        })
    }

    async fn accelerated(&self) -> bool {
        false
    }

    async fn start(
        &self,
        _launch: &EmbeddingLaunch,
    ) -> sourcework_core::shared::error::Result<Arc<RunningLlamaServer>> {
        Ok(Arc::new(RunningLlamaServer::new(
            self.endpoint.clone(),
            "stand-in",
            None,
            Arc::new(|| true),
        )))
    }
}

/// A model file that is all header. Opening a library reads the active
/// model's header before anything can swap the starter, so the file has to
/// say the same as [`StandIn::header`].
pub fn model_file() -> Vec<u8> {
    const UINT32: u32 = 4;
    const STRING: u32 = 8;
    fn string(bytes: &mut Vec<u8>, text: &str) {
        bytes.extend((text.len() as u64).to_le_bytes());
        bytes.extend(text.as_bytes());
    }
    let numbers = [
        ("general.file_type".to_owned(), FILE_TYPE_F16),
        (format!("{ARCHITECTURE}.context_length"), TRAINED_TOKENS),
        (format!("{ARCHITECTURE}.embedding_length"), DIMENSION),
        (format!("{ARCHITECTURE}.pooling_type"), POOLING_LAST),
    ];
    let mut bytes = b"GGUF".to_vec();
    bytes.extend(3u32.to_le_bytes());
    bytes.extend(0u64.to_le_bytes());
    bytes.extend((numbers.len() as u64 + 1).to_le_bytes());
    string(&mut bytes, "general.architecture");
    bytes.extend(STRING.to_le_bytes());
    string(&mut bytes, ARCHITECTURE);
    for (key, value) in numbers {
        string(&mut bytes, &key);
        bytes.extend(UINT32.to_le_bytes());
        bytes.extend(value.to_le_bytes());
    }
    bytes
}
