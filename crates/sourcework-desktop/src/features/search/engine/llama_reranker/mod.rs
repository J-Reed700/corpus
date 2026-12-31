//! The cross-encoder search orders its shortlist with, served by the bundled
//! llama-server's `/v1/rerank`.
//!
//! [`LlamaReranker`] starts its server on first use through a
//! [`RerankServerStarter`] and starts it again when its process is gone. A
//! model that is not downloaded, a server that would not start, or one too
//! slow to answer in time leaves search in its first-stage order; each is
//! logged once.

mod client;
mod launch;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use sourcework_core::shared::error::{AppError, Result};
use sourcework_core::shared::runtime::background::BackgroundTasks;

use super::reranker::{RerankResult, Reranker};
use crate::infrastructure::llama_server::{InFlightGuard, RunningLlamaServer};
use client::Failure;
use sourcework_core::shared::error::WithCauses;

pub use launch::{RerankLaunch, RerankServerStarter, RERANK_SLOTS, RERANK_WINDOW_TOKENS};

/// Default idle window after which an unused reranker `llama-server` (~0.5–1.5 GB)
/// is unloaded so idle sessions do not retain it in RAM/VRAM.
pub const DEFAULT_RERANKER_IDLE_TTL: Duration = Duration::from_secs(5 * 60);

/// How long after a server fails to start search waits before trying again.
const START_RETRY_DELAY: Duration = Duration::from_secs(5 * 60);

/// How long after a request runs out of time search waits before asking
/// again: a server this slow will not be quicker on the next turn.
const TOO_SLOW_RETRY_DELAY: Duration = Duration::from_secs(60 * 60);

/// The longest one query's passages may take to score. A GPU takes seconds;
/// past this a turn gains less from the order than it loses waiting for it.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// Where the server comes from: the GGUF it serves and who starts it.
struct Serving {
    gguf: PathBuf,
    starter: Arc<dyn RerankServerStarter>,
}

/// A reranker on a llama-server.
pub struct LlamaReranker {
    serving: parking_lot::RwLock<Serving>,
    http: reqwest::Client,
    /// The server answering now. Held across a start, so concurrent searches
    /// start one server between them.
    server: tokio::sync::Mutex<Option<Arc<RunningLlamaServer>>>,
    /// Wakes the idle reaper when a server starts so idle periods without a
    /// running server incur zero timer wakeups.
    started_notify: Arc<tokio::sync::Notify>,
    /// No request is tried before this: a start failed, or one ran out of
    /// time.
    resting_until: parking_lot::Mutex<Option<Instant>>,
    request_timeout: Duration,
    told_missing: AtomicBool,
    told_failed: AtomicBool,
    told_slow: AtomicBool,
}

impl std::fmt::Debug for LlamaReranker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LlamaReranker")
            .field("gguf", &self.serving.read().gguf)
            .finish_non_exhaustive()
    }
}

impl LlamaReranker {
    /// The reranker in `gguf`, served by servers `starter` starts. Nothing
    /// starts until the first query.
    pub fn new(gguf: impl Into<PathBuf>, starter: Arc<dyn RerankServerStarter>) -> Result<Self> {
        let http = sourcework_core::shared::http::loopback_client_builder()
            .build()
            .map_err(|e| {
                AppError::ModelLoadFailed(format!("No HTTP client: {}", WithCauses(&e)))
            })?;
        Ok(Self {
            serving: parking_lot::RwLock::new(Serving {
                gguf: gguf.into(),
                starter,
            }),
            http,
            server: tokio::sync::Mutex::new(None),
            started_notify: Arc::new(tokio::sync::Notify::new()),
            resting_until: parking_lot::Mutex::new(None),
            request_timeout: REQUEST_TIMEOUT,
            told_missing: AtomicBool::new(false),
            told_failed: AtomicBool::new(false),
            told_slow: AtomicBool::new(false),
        })
    }

    /// Serve the reranker in `gguf` through `starter` from the next query on,
    /// as tools that run without the app do.
    pub async fn serve_from(
        &self,
        gguf: impl Into<PathBuf>,
        starter: Arc<dyn RerankServerStarter>,
    ) {
        let mut server = self.server.lock().await;
        *self.serving.write() = Serving {
            gguf: gguf.into(),
            starter,
        };
        *server = None;
        *self.resting_until.lock() = None;
    }

    /// Stop the server, if one runs, so nothing holds the model file open.
    /// Waits for the backing process to exit so disk deletion (e.g. Windows
    /// sharing locks) sees the file closed.
    pub async fn release(&self) {
        let detached = self.server.lock().await.take();
        if let Some(server) = detached {
            server.stop_and_wait().await;
        }
    }

    /// Atomically stop the reranking server if it is running on the GPU with
    /// zero in-flight requests, clearing the cached handle under `self.server`
    /// before awaiting process exit.
    ///
    /// Never waits for `self.server`: a start holds it while its own admission
    /// asks every idle server to make room, this one included, so waiting here
    /// would be waiting for ourselves. A server being started is not idle.
    pub async fn try_stop_if_idle(&self) -> Option<(String, u64)> {
        let (name, bytes, server) = {
            let mut guard = self.server.try_lock().ok()?;
            let bytes = guard.as_ref()?.try_begin_stop()?;
            let server = guard.take()?;
            let name = self.serving.read().gguf.file_name().map_or_else(
                || "reranking server".to_owned(),
                |n| n.to_string_lossy().into_owned(),
            );
            (name, bytes, server)
        };
        tracing::info!(
            model = %name,
            role = "reranking server",
            "Stopping an idle server to make room"
        );
        server.stop_and_wait().await;
        Some((name, bytes))
    }

    /// Evict the cached reranker server if no request is in flight and it has
    /// been idle for at least `idle_ttl`. Returns `true` when an idle server
    /// was unloaded.
    pub async fn reap_if_idle(&self, idle_ttl: Duration) -> bool {
        let evicted = {
            let mut guard = self.server.lock().await;
            let should_evict = guard
                .as_ref()
                .is_some_and(|server| server.in_flight() == 0 && server.idle_for() >= idle_ttl);
            if should_evict {
                guard.take()
            } else {
                None
            }
        };
        if let Some(dropped) = evicted {
            dropped.stop_and_wait().await;
            tracing::info!(
                idle_secs = idle_ttl.as_secs(),
                "reranking.server.evicted_idle"
            );
            return true;
        }
        false
    }

    /// Spawn an event-driven background reaper that stops the reranker server
    /// after `idle_ttl` of inactivity. Incurs zero timer wakeups while no
    /// reranker server is running.
    pub fn spawn_idle_reaper(self: &Arc<Self>, idle_ttl: Duration, background: &BackgroundTasks) {
        let weak: Weak<Self> = Arc::downgrade(self);
        let notify = Arc::clone(&self.started_notify);
        let cancel = background.token();
        let _ = background.spawn(async move {
            loop {
                let notified = notify.notified();
                tokio::pin!(notified);
                notified.as_mut().enable();

                let Some(reranker) = weak.upgrade() else {
                    break;
                };
                let next_wait = {
                    let guard = reranker.server.lock().await;
                    guard.as_ref().map(|server| {
                        if server.in_flight() > 0 {
                            idle_ttl
                        } else {
                            idle_ttl.saturating_sub(server.idle_for())
                        }
                    })
                };
                drop(reranker);

                match next_wait {
                    None => {
                        tokio::select! {
                            biased;
                            _ = cancel.cancelled() => break,
                            _ = notified => {}
                        }
                    }
                    Some(delay) => {
                        let sleep_for = delay.max(Duration::from_secs(1));
                        tokio::select! {
                            biased;
                            _ = cancel.cancelled() => break,
                            _ = notified => {}
                            _ = tokio::time::sleep(sleep_for) => {
                                let Some(reranker) = weak.upgrade() else {
                                    break;
                                };
                                let _ = reranker.reap_if_idle(idle_ttl).await;
                            }
                        }
                    }
                }
            }
        });
    }

    /// The GGUF it serves.
    pub fn gguf(&self) -> PathBuf {
        self.serving.read().gguf.clone()
    }

    /// The running server paired with an in-flight guard acquired *before*
    /// releasing `self.server`, so concurrent idle eviction can never stop the
    /// server in the gap before the HTTP request starts.
    async fn server(&self) -> Result<(Arc<RunningLlamaServer>, InFlightGuard)> {
        let mut current = self.server.lock().await;
        if let Some(server) = current.as_ref().filter(|server| server.alive()) {
            if let Some(guard) = server.try_request_owned() {
                return Ok((Arc::clone(server), guard));
            }
        }
        if self.resting() {
            return Err(AppError::ModelLoadFailed(
                "Reranking server is resting after a recent failure or timeout".into(),
            ));
        }
        let (gguf, starter) = {
            let serving = self.serving.read();
            (serving.gguf.clone(), Arc::clone(&serving.starter))
        };
        let launch = RerankLaunch::new(gguf, starter.accelerated().await);
        match starter.start(&launch).await {
            Ok(server) => {
                self.told_failed.store(false, Ordering::SeqCst);
                tracing::info!(
                    model = %launch.name,
                    gpu_bytes = ?server.gpu_bytes(),
                    "reranking.server.started"
                );
                let guard = server.try_request_owned().ok_or_else(|| {
                    AppError::ModelLoadFailed(
                        "Newly started reranking server is already stopping".into(),
                    )
                })?;
                *current = Some(Arc::clone(&server));
                self.started_notify.notify_one();
                Ok((server, guard))
            }
            Err(error) => {
                self.rest_for(START_RETRY_DELAY);
                if self.told_failed.swap(true, Ordering::SeqCst) {
                    tracing::debug!(%error, "reranking.server.failed");
                } else {
                    tracing::warn!(
                        %error,
                        retry_after_secs = START_RETRY_DELAY.as_secs(),
                        "reranking.server.failed; search keeps its first-stage order"
                    );
                }
                Err(error)
            }
        }
    }

    fn rest_for(&self, delay: Duration) {
        *self.resting_until.lock() = Some(Instant::now() + delay);
    }

    fn resting(&self) -> bool {
        self.resting_until
            .lock()
            .is_some_and(|until| Instant::now() < until)
    }

    /// Score `documents` on `server`, within the request bound.
    async fn ask(
        &self,
        server: &RunningLlamaServer,
        query: &str,
        documents: &[String],
    ) -> std::result::Result<Vec<RerankResult>, Failure> {
        client::rerank(&self.http, server, query, documents, self.request_timeout).await
    }
}

fn transport_error(server: &RunningLlamaServer, error: &reqwest::Error) -> AppError {
    AppError::Other(format!(
        "The reranking server at {} did not answer: {}",
        server.endpoint(),
        WithCauses(error)
    ))
}

#[async_trait]
impl Reranker for LlamaReranker {
    fn is_available(&self) -> bool {
        let gguf = self.gguf();
        if !gguf.is_file() {
            if !self.told_missing.swap(true, Ordering::SeqCst) {
                tracing::info!(
                    path = %gguf.display(),
                    "reranking.model.missing; search keeps its first-stage order until it is \
                     downloaded"
                );
            }
            return false;
        }
        !self.resting()
    }

    /// One score per document, by its index; `top_k` is ignored, since the
    /// fusion needs every candidate's rank.
    async fn rerank(
        &self,
        query: &str,
        documents: Vec<String>,
        _top_k: usize,
    ) -> Result<Vec<RerankResult>> {
        if documents.is_empty() {
            return Ok(Vec::new());
        }
        let (query, documents) = client::fitted(query, documents, RERANK_WINDOW_TOKENS);
        let (server, _in_flight) = self.server().await?;
        let error = match self.ask(&server, &query, &documents).await {
            Ok(results) => return Ok(results),
            Err(Failure::Server(error)) => return Err(error),
            Err(Failure::Transport(error)) => error,
        };
        drop(_in_flight);
        if error.is_timeout() {
            {
                let mut current = self.server.lock().await;
                let is_current = current
                    .as_ref()
                    .is_some_and(|active| Arc::ptr_eq(active, &server));
                if is_current {
                    self.rest_for(TOO_SLOW_RETRY_DELAY);
                    // Its last holder gone, it stops holding memory, and the next try
                    // places it afresh: the GPU may have room by then.
                    *current = None;
                }
            }
            if !self.told_slow.swap(true, Ordering::SeqCst) {
                tracing::warn!(
                    timeout_secs = self.request_timeout.as_secs(),
                    passages = documents.len(),
                    "reranking.too_slow; search keeps its first-stage order"
                );
            }
            return Err(transport_error(&server, &error));
        }
        if server.alive() {
            return Err(transport_error(&server, &error));
        }
        tracing::warn!(
            endpoint = server.endpoint(),
            error = %WithCauses(&error),
            "reranking.server.died; starting it again"
        );
        let (server, _in_flight) = self.server().await?;
        self.ask(&server, &query, &documents)
            .await
            .map_err(|failure| match failure {
                Failure::Server(error) => error,
                Failure::Transport(error) => transport_error(&server, &error),
            })
    }
}

#[cfg(test)]
mod tests;
