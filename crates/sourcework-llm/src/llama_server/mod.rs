//! A bundled llama-server that answers one feature's requests: where it
//! listens, the key it wants, what it holds on the GPU, and whether its
//! process is still up. Starting one is the composition root's job; the
//! embedding and reranking adapters only hold the handle. `tokenize` asks a
//! llama-server how many tokens a text is.

mod tokenize;

pub use tokenize::ServerTokenizer;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

type StopFn = Arc<dyn Fn() -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

struct FlightState {
    in_flight: u32,
    stopping: bool,
    last_used: Instant,
}

/// A running llama-server.
pub struct RunningLlamaServer {
    endpoint: String,
    /// Sent as the bearer token on every request. Never logged.
    api_token: String,
    gpu_bytes: Option<u64>,
    alive: Arc<dyn Fn() -> bool + Send + Sync>,
    stop: Option<StopFn>,
    /// Tracks in-flight request count, idle timestamp, and atomic stop claim
    /// under one lock so eviction can never race a newly admitted request.
    flight: parking_lot::Mutex<FlightState>,
}

impl RunningLlamaServer {
    /// The server at `endpoint`. `alive` reads its process's state, and
    /// whoever holds what it captures keeps the process running.
    pub fn new(
        endpoint: impl Into<String>,
        api_token: impl Into<String>,
        gpu_bytes: Option<u64>,
        alive: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Self {
        Self {
            endpoint: endpoint.into(),
            api_token: api_token.into(),
            gpu_bytes,
            alive,
            stop: None,
            flight: parking_lot::Mutex::new(FlightState {
                in_flight: 0,
                stopping: false,
                last_used: Instant::now(),
            }),
        }
    }

    /// Attach an async stop hook invoked by [`Self::stop_and_wait`] so callers
    /// can wait for the underlying process to exit and release GPU memory.
    pub fn with_stop<F, Fut>(mut self, stop: F) -> Self
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.stop = Some(Arc::new(move || Box::pin(stop())));
        self
    }

    /// Base URL, e.g. `http://127.0.0.1:53412`.
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    pub fn api_token(&self) -> &str {
        &self.api_token
    }

    /// GPU memory the server holds; `None` on the CPU.
    pub fn gpu_bytes(&self) -> Option<u64> {
        self.gpu_bytes
    }

    /// Whether its process is still running and not claimed for shutdown.
    pub fn alive(&self) -> bool {
        !self.flight.lock().stopping && (self.alive)()
    }

    /// Requests in flight to it now.
    pub fn in_flight(&self) -> u32 {
        self.flight.lock().in_flight
    }

    /// How long the server has been idle with zero in-flight requests.
    /// Returns `Duration::ZERO` while any request is in flight.
    pub fn idle_for(&self) -> Duration {
        let state = self.flight.lock();
        if state.in_flight > 0 {
            return Duration::ZERO;
        }
        state.last_used.elapsed()
    }

    /// Atomically claim one request slot if the server has not begun stopping.
    /// Callers must invoke this before releasing their server slot lock so
    /// eviction can never stop the server after handing it out.
    pub fn try_request_owned(self: &Arc<Self>) -> Option<InFlightGuard> {
        let mut state = self.flight.lock();
        if state.stopping {
            return None;
        }
        state.in_flight = state.in_flight.saturating_add(1);
        state.last_used = Instant::now();
        Some(InFlightGuard {
            server: Arc::clone(self),
        })
    }

    /// Atomically claim this server for shutdown if it is alive, has zero
    /// in-flight requests, and holds GPU memory. Once this returns `Some`,
    /// no new [`Self::try_request_owned`] call can succeed on this server.
    pub fn try_begin_stop(&self) -> Option<u64> {
        let bytes = self.gpu_bytes.filter(|b| *b > 0)?;
        let mut state = self.flight.lock();
        if state.stopping || state.in_flight > 0 || !(self.alive)() {
            return None;
        }
        state.stopping = true;
        Some(bytes)
    }

    /// Mark the server as stopping and await its backing process exit, if a
    /// stop hook was attached.
    pub async fn stop_and_wait(&self) {
        self.flight.lock().stopping = true;
        if let Some(stop) = &self.stop {
            stop().await;
        }
    }

    /// Count one request in flight until the guard drops.
    pub fn request(&self) -> InFlight<'_> {
        let mut state = self.flight.lock();
        state.in_flight = state.in_flight.saturating_add(1);
        state.last_used = Instant::now();
        InFlight {
            flight: &self.flight,
        }
    }
}

/// Owned RAII guard for one request in flight to a server.
pub struct InFlightGuard {
    server: Arc<RunningLlamaServer>,
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        let mut state = self.server.flight.lock();
        state.last_used = Instant::now();
        state.in_flight = state.in_flight.saturating_sub(1);
    }
}

/// One request in flight to a server.
pub struct InFlight<'a> {
    flight: &'a parking_lot::Mutex<FlightState>,
}

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        let mut state = self.flight.lock();
        state.last_used = Instant::now();
        state.in_flight = state.in_flight.saturating_sub(1);
    }
}
