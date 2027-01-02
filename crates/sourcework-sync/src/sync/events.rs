//! In-process real-time delta event hub and PostgreSQL `LISTEN`/`NOTIFY`
//! wire envelope for sub-100ms SSE wakeups.

use std::collections::HashMap;
use std::sync::RwLock;

use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use uuid::Uuid;

/// PostgreSQL `LISTEN`/`NOTIFY` channel name used to bridge delta wakeups
/// across horizontally scaled `sourcework-sync` instances.
pub const PG_NOTIFY_CHANNEL: &str = "sourcework_sync_events";

/// Per-user broadcast ring-buffer capacity for in-process SSE subscribers.
///
/// Memory & backpressure guard: bounds queued unread notifications per active
/// user inside the server process. Subscribers that lag past this ring buffer
/// receive an explicit SSE `resync` event instructing them to call `/v1/sync/pull`
/// from their last acknowledged sequence, so no delta is ever lost.
const USER_CHANNEL_CAPACITY: usize = 1024;

/// Compact zero-knowledge delta wakeup emitted when a push or conflict
/// resolution commits new applied operations in `document_ops`.
///
/// Deliberately carries ONLY opaque routing metadata (never plaintext content
/// or titles) so both PostgreSQL `NOTIFY` (8 KiB payload limit) and SSE
/// wakeups preserve zero-knowledge E2EE guarantees.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncDeltaEvent {
    pub user_id: i64,
    pub device_id: Uuid,
    pub high_watermark_seq: i64,
    pub op_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflict_id: Option<i64>,
}

/// Wire payload emitted over PostgreSQL `pg_notify('sourcework_sync_events', ...)`.
///
/// Carries `origin_instance_id` so the originating server process skips echo
/// notifications that it has already fanned out in-process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PgNotifyEnvelope {
    pub origin_instance_id: Uuid,
    pub event: SyncDeltaEvent,
}

/// Per-user in-process broadcast hub backing `GET /v1/sync/stream`.
#[derive(Debug)]
pub struct SyncEventHub {
    instance_id: Uuid,
    channels: RwLock<HashMap<i64, broadcast::Sender<SyncDeltaEvent>>>,
}

impl Default for SyncEventHub {
    fn default() -> Self {
        Self::new()
    }
}

impl SyncEventHub {
    pub fn new() -> Self {
        Self {
            instance_id: Uuid::now_v7(),
            channels: RwLock::new(HashMap::new()),
        }
    }

    /// Unique UUIDv7 identifying this server process for `LISTEN/NOTIFY`
    /// echo suppression.
    pub fn instance_id(&self) -> Uuid {
        self.instance_id
    }

    /// Subscribes to delta wakeup events for `user_id`.
    pub fn subscribe(&self, user_id: i64) -> broadcast::Receiver<SyncDeltaEvent> {
        let mut guard = self
            .channels
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let sender = guard
            .entry(user_id)
            .or_insert_with(|| broadcast::channel(USER_CHANNEL_CAPACITY).0);
        sender.subscribe()
    }

    /// Publishes `event` to all active subscribers for `event.user_id`.
    /// Prunes idle channels with zero remaining subscribers.
    pub fn publish(&self, event: SyncDeltaEvent) {
        let user_id = event.user_id;
        let maybe_sender = {
            let guard = self
                .channels
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.get(&user_id).cloned()
        };

        if let Some(sender) = maybe_sender
            && sender.send(event).is_err()
        {
            let mut guard = self
                .channels
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if guard
                .get(&user_id)
                .is_some_and(|existing| existing.receiver_count() == 0)
            {
                guard.remove(&user_id);
            }
        }
    }

    /// Returns the number of active subscribers currently attached for `user_id`.
    pub fn active_subscribers(&self, user_id: i64) -> usize {
        let guard = self
            .channels
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard
            .get(&user_id)
            .map_or(0, broadcast::Sender::receiver_count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hub_scopes_events_per_tenant_and_prunes_idle_channels() {
        let hub = SyncEventHub::new();
        assert_eq!(hub.instance_id().get_version_num(), 7);

        let mut rx_a = hub.subscribe(10);
        let mut rx_b = hub.subscribe(20);
        assert_eq!(hub.active_subscribers(10), 1);
        assert_eq!(hub.active_subscribers(20), 1);

        let dev = Uuid::now_v7();
        hub.publish(SyncDeltaEvent {
            user_id: 10,
            device_id: dev,
            high_watermark_seq: 42,
            op_count: 3,
            conflict_id: None,
        });

        let received = rx_a.try_recv().unwrap();
        assert_eq!(received.user_id, 10);
        assert_eq!(received.high_watermark_seq, 42);
        assert_eq!(received.op_count, 3);
        assert!(rx_b.try_recv().is_err());

        drop(rx_a);
        hub.publish(SyncDeltaEvent {
            user_id: 10,
            device_id: dev,
            high_watermark_seq: 43,
            op_count: 1,
            conflict_id: Some(7),
        });
        assert_eq!(hub.active_subscribers(10), 0);
    }

    #[test]
    fn pg_notify_envelope_round_trips_compactly() {
        let envelope = PgNotifyEnvelope {
            origin_instance_id: Uuid::now_v7(),
            event: SyncDeltaEvent {
                user_id: 99,
                device_id: Uuid::now_v7(),
                high_watermark_seq: 512,
                op_count: 2,
                conflict_id: Some(11),
            },
        };
        let encoded = serde_json::to_string(&envelope).unwrap();
        assert!(encoded.len() < 512);
        let decoded: PgNotifyEnvelope = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, envelope);
    }
}
