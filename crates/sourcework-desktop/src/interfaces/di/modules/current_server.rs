//! Tracks the most recently started bundled pooling server handle for one role
//! so `PoolingServers::start` can reuse the existing `RunningLlamaServer` when
//! `SidecarManager::start_shared` returns the exact same live `SidecarHandle`.
//!
//! Idle GPU eviction is NOT handled here — it is owned atomically by
//! `EmbeddingRuntime` and `LlamaReranker` under their own request/server gates
//! via `IdleServer::try_stop_if_idle`.

use std::sync::{Arc, Weak};

use crate::features::llm::engine::sidecar_manager::SidecarHandle;
use crate::infrastructure::llama_server::RunningLlamaServer;

/// The server of one role running now: the embedding server, or the
/// reranking server.
pub(crate) struct CurrentServer {
    /// What logs call it before it has a model's name.
    role: &'static str,
    current: parking_lot::Mutex<Option<Current>>,
}

struct Current {
    server: Weak<RunningLlamaServer>,
    handle: Weak<SidecarHandle>,
}

impl CurrentServer {
    pub(crate) fn new(role: &'static str) -> Self {
        Self {
            role,
            current: parking_lot::Mutex::new(None),
        }
    }

    /// What it is, for messages.
    pub(super) fn role(&self) -> &'static str {
        self.role
    }

    pub(super) fn record(
        &self,
        server: &Arc<RunningLlamaServer>,
        handle: &Arc<SidecarHandle>,
    ) {
        *self.current.lock() = Some(Current {
            server: Arc::downgrade(server),
            handle: Arc::downgrade(handle),
        });
    }

    /// Return the existing `RunningLlamaServer` handle when `handle` is the
    /// exact same live `SidecarHandle` already recorded for this role.
    pub(super) fn reuse_if_same_handle(
        &self,
        handle: &Arc<SidecarHandle>,
    ) -> Option<Arc<RunningLlamaServer>> {
        let current = self.current.lock();
        let current = current.as_ref()?;
        let current_handle = current
            .handle
            .upgrade()
            .filter(|h| h.is_running())?;
        if !Arc::ptr_eq(&current_handle, handle) {
            return None;
        }
        current.server.upgrade().filter(|s| s.alive())
    }
}
