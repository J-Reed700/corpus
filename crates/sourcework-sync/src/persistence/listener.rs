//! PostgreSQL `LISTEN`/`NOTIFY` bridge forwarding cross-instance sync delta
//! and credential events on channel `sourcework_sync_events` into the
//! in-process `SyncEventHub`.

use std::sync::Arc;
use std::time::Duration;

use sqlx::postgres::PgListener;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tracing::{debug, warn};

use crate::persistence::db::Database;
use crate::sync::events::{PG_NOTIFY_CHANNEL, PgNotifyEnvelope, SyncEventHub};

const INITIAL_BACKOFF: Duration = Duration::from_millis(250);
const MAX_BACKOFF: Duration = Duration::from_secs(10);

/// How long the listener may stay silent before it is asked whether it is still
/// connected, and how long it then has to answer. A connection that a firewall
/// or a failover dropped reports nothing until something is sent on it, so this
/// bounds how late another instance's revocation can arrive.
pub const LISTENER_CHECK_INTERVAL: Duration = Duration::from_secs(15);

/// Spawns a background PostgreSQL `LISTEN` task forwarding cross-instance
/// `sourcework_sync_events` notifications into the in-process [`SyncEventHub`].
///
/// The listener has a connection of its own, outside the pool that serves
/// requests, and checks it every `check_interval` without a notification.
///
/// Notifications originating from this same process (`origin_instance_id ==
/// hub.instance_id()`) are ignored because the service already publishes them
/// directly in-process on commit.
pub fn spawn_pg_notify_bridge(
    database: Database,
    hub: Arc<SyncEventHub>,
    check_interval: Duration,
) -> JoinHandle<()> {
    // raw-spawn: long-lived PostgreSQL LISTEN/NOTIFY bridge owned and aborted by main.rs on shutdown
    tokio::spawn(async move {
        let mut backoff = INITIAL_BACKOFF;

        while !database.is_closed() {
            match connect(&database).await {
                Ok(mut listener) => {
                    // PostgreSQL keeps nothing for a listener that is not connected.
                    hub.disconnect_all();
                    debug!(channel = PG_NOTIFY_CHANNEL, "pg notify bridge listening");
                    forward(&mut listener, &hub, check_interval, &mut backoff).await;
                }
                Err(error) => warn!(%error, "failed to attach PgListener; retrying"),
            }
            tokio::time::sleep(backoff).await;
            backoff = (backoff * 2).min(MAX_BACKOFF);
        }
        debug!("pg notify bridge stopping because database pool closed");
    })
}

async fn connect(database: &Database) -> Result<PgListener, sqlx::Error> {
    // A pool per attempt: a dropped listener hands its connection back in the
    // background, which on a dead connection would hold up the next attempt.
    let mut listener = PgListener::connect_with(&database.dedicated_connection_pool()).await?;
    // Reconnecting here instead tells the hub about every gap.
    listener.eager_reconnect(false);
    listener.listen(PG_NOTIFY_CHANNEL).await?;
    Ok(listener)
}

/// Forwards notifications until the connection is lost.
async fn forward(
    listener: &mut PgListener,
    hub: &SyncEventHub,
    check_interval: Duration,
    backoff: &mut Duration,
) {
    loop {
        // `recv()` would hide a lost connection and what it missed.
        match timeout(check_interval, listener.try_recv()).await {
            Ok(Ok(Some(notification))) => {
                *backoff = INITIAL_BACKOFF;
                match serde_json::from_str::<PgNotifyEnvelope>(notification.payload()) {
                    Ok(envelope) if envelope.origin_instance_id != hub.instance_id() => {
                        hub.publish(envelope.event);
                    }
                    Ok(_) => {}
                    Err(error) => warn!(
                        %error,
                        channel = notification.channel(),
                        "ignoring malformed sync notify payload"
                    ),
                }
            }
            Ok(Ok(None)) => {
                warn!("pg notify listener lost its connection; reconnecting");
                return;
            }
            Ok(Err(error)) => {
                warn!(%error, "pg notify listener recv failed; reconnecting");
                return;
            }
            Err(_silent) => {
                let check = sqlx::query("SELECT 1").execute(&mut *listener);
                match timeout(check_interval, check).await {
                    Ok(Ok(_)) => *backoff = INITIAL_BACKOFF,
                    Ok(Err(error)) => {
                        warn!(%error, "pg notify listener check failed; reconnecting");
                        return;
                    }
                    Err(_) => {
                        warn!("pg notify listener did not answer; reconnecting");
                        return;
                    }
                }
            }
        }
    }
}
