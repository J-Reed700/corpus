//! Cooperative cancellation tokens and per-client in-flight request registry
//! for MCP `notifications/cancelled`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::Value;
use sourcework_hub::domain::ClientId;
use tokio::sync::watch;

/// JSON-RPC error code returned when a request is cancelled by the client via
/// `notifications/cancelled`.
pub const REQUEST_CANCELLED: i64 = -32800;

/// Lightweight, cloneable, race-free cancellation token backed by
/// `tokio::sync::watch`.
#[derive(Clone, Debug)]
pub struct CancellationToken {
    tx: Arc<watch::Sender<bool>>,
}

impl Default for CancellationToken {
    fn default() -> Self {
        Self::new()
    }
}

impl CancellationToken {
    pub fn new() -> Self {
        let (tx, _rx) = watch::channel(false);
        Self { tx: Arc::new(tx) }
    }

    pub fn cancel(&self) {
        let _ = self.tx.send_replace(true);
    }

    pub fn is_cancelled(&self) -> bool {
        *self.tx.borrow()
    }

    /// Resolves immediately if already cancelled, or as soon as [`Self::cancel`]
    /// is invoked from another task.
    pub async fn cancelled(&self) {
        let mut rx = self.tx.subscribe();
        if *rx.borrow_and_update() {
            return;
        }
        let _ = rx.wait_for(|&cancelled| cancelled).await;
    }

    fn same_token(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.tx, &other.tx)
    }
}

/// Hashable key for a JSON-RPC request `id` (string or number).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RequestIdKey {
    String(String),
    Signed(i64),
    Unsigned(u64),
    Canonical(String),
}

impl RequestIdKey {
    pub fn from_json(id: &Value) -> Option<Self> {
        match id {
            Value::String(s) => Some(Self::String(s.clone())),
            Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    Some(Self::Signed(i))
                } else if let Some(u) = n.as_u64() {
                    Some(Self::Unsigned(u))
                } else {
                    Some(Self::Canonical(n.to_string()))
                }
            }
            _ => None,
        }
    }
}

type InFlightMap = HashMap<(ClientId, RequestIdKey), CancellationToken>;

/// Tracks active in-flight MCP requests scoped by `(ClientId, RequestIdKey)` so
/// a client can cancel only its own running requests via `notifications/cancelled`.
#[derive(Clone, Default)]
pub struct InFlightRequests {
    entries: Arc<Mutex<InFlightMap>>,
}

impl InFlightRequests {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a request and return its [`CancellationToken`] paired with an
    /// RAII guard that removes the entry when the request completes or drops.
    pub fn register(
        &self,
        client: ClientId,
        id: &Value,
    ) -> Option<(CancellationToken, RequestGuard)> {
        let key = (client, RequestIdKey::from_json(id)?);
        let token = CancellationToken::new();
        {
            let mut guard = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
            guard.insert(key.clone(), token.clone());
        }
        Some((
            token.clone(),
            RequestGuard {
                entries: Arc::clone(&self.entries),
                key,
                token,
            },
        ))
    }

    /// Cancel an active request owned by `client`. Returns `true` if a matching
    /// in-flight request was found and signalled.
    pub fn cancel(&self, client: &ClientId, id: &Value) -> bool {
        let Some(id_key) = RequestIdKey::from_json(id) else {
            return false;
        };
        let token = {
            let guard = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
            guard.get(&(client.clone(), id_key)).cloned()
        };
        if let Some(token) = token {
            token.cancel();
            true
        } else {
            false
        }
    }
}

/// Removes an in-flight request token on drop if it is still the active entry
/// for its `(ClientId, RequestIdKey)`.
pub struct RequestGuard {
    entries: Arc<Mutex<InFlightMap>>,
    key: (ClientId, RequestIdKey),
    token: CancellationToken,
}

impl Drop for RequestGuard {
    fn drop(&mut self) {
        let mut guard = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        let should_remove = guard
            .get(&self.key)
            .is_some_and(|existing| existing.same_token(&self.token));
        if should_remove {
            guard.remove(&self.key);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[tokio::test]
    async fn cancels_only_matching_client_and_cleans_up_on_drop() {
        let registry = InFlightRequests::new();
        let Ok(client_a) = ClientId::new("client-a") else {
            return;
        };
        let Ok(client_b) = ClientId::new("client-b") else {
            return;
        };

        let Some((token_a, guard_a)) = registry.register(client_a.clone(), &json!(42)) else {
            return;
        };
        assert!(!token_a.is_cancelled());

        // Different client cannot cancel client_a's request.
        assert!(!registry.cancel(&client_b, &json!(42)));
        assert!(!token_a.is_cancelled());

        // Matching client cancels immediately.
        assert!(registry.cancel(&client_a, &json!(42)));
        assert!(token_a.is_cancelled());
        token_a.cancelled().await;

        drop(guard_a);
        assert!(!registry.cancel(&client_a, &json!(42)));
    }
}
