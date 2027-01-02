//! PostgreSQL `LISTEN`/`NOTIFY` bridge forwarding cross-instance sync delta
//! wakeups on channel `sourcework_sync_events` into the in-process `SyncEventHub`.

use std::sync::Arc;
use std::time::Duration;

use sqlx::postgres::PgListener;
use tokio::task::JoinHandle;
use tracing::{debug, warn};

use crate::persistence::db::Database;
use crate::sync::events::{PG_NOTIFY_CHANNEL, PgNotifyEnvelope, SyncEventHub};

/// Spawns a background PostgreSQL `LISTEN` task forwarding cross-instance
/// `sourcework_sync_events` notifications into the in-process [`SyncEventHub`].
///
/// Notifications originating from this same process (`origin_instance_id ==
/// hub.instance_id()`) are ignored because the service already publishes them
/// directly in-process on commit.
pub fn spawn_pg_notify_bridge(database: Database, hub: Arc<SyncEventHub>) -> JoinHandle<()> {
    // raw-spawn: long-lived PostgreSQL LISTEN/NOTIFY bridge owned and aborted by main.rs on shutdown
    tokio::spawn(async move {
        let mut backoff = Duration::from_millis(250);
        let max_backoff = Duration::from_secs(10);

        loop {
            let pool = database.sqlx_pool();
            let mut listener = match PgListener::connect_with(pool).await {
                Ok(listener) => listener,
                Err(sqlx::Error::PoolClosed) => {
                    debug!("pg notify bridge stopping because database pool closed");
                    break;
                }
                Err(error) => {
                    warn!(%error, "failed to attach PgListener; retrying");
                    tokio::time::sleep(backoff).await;
                    backoff = (backoff * 2).min(max_backoff);
                    continue;
                }
            };

            if let Err(error) = listener.listen(PG_NOTIFY_CHANNEL).await {
                if matches!(error, sqlx::Error::PoolClosed) {
                    debug!("pg notify bridge stopping because database pool closed");
                    break;
                }
                warn!(%error, channel = PG_NOTIFY_CHANNEL, "failed to LISTEN; retrying");
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(max_backoff);
                continue;
            }

            backoff = Duration::from_millis(250);
            debug!(channel = PG_NOTIFY_CHANNEL, "pg notify bridge listening");

            loop {
                match listener.recv().await {
                    Ok(notification) => {
                        match serde_json::from_str::<PgNotifyEnvelope>(notification.payload()) {
                            Ok(envelope) => {
                                if envelope.origin_instance_id != hub.instance_id() {
                                    hub.publish(envelope.event);
                                }
                            }
                            Err(error) => {
                                warn!(
                                    %error,
                                    channel = notification.channel(),
                                    "ignoring malformed sync notify payload"
                                );
                            }
                        }
                    }
                    Err(sqlx::Error::PoolClosed) => {
                        debug!("pg notify bridge exiting on pool close");
                        return;
                    }
                    Err(error) => {
                        warn!(%error, "pg notify listener recv failed; reconnecting");
                        break;
                    }
                }
            }
        }
    })
}
