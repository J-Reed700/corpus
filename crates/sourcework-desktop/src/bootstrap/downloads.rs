//! Starts what the download feature runs in the background: the listeners that
//! react to a transfer, and the queue that starts the ones still waiting.

use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Manager};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use super::background_workers::BackgroundWorkers;
use crate::features::download::download_repository::DownloadRepository;
use crate::features::download::events::infra_events::DownloadEventBridge;
use crate::features::download::saga::DownloadSaga;
use crate::infrastructure::events::event_bus::EventBus;
use crate::interfaces::di::Container;
use sourcework_core::application::ports::download_manager::DownloadManager;
use sourcework_core::shared::runtime::background::BackgroundTasks;
use sourcework_core::shared::runtime::supervised_task::supervise_cancellable;

/// How long the queue waits before it tries again after a failure.
const RETRY_BACKOFF: Duration = Duration::from_secs(5);

/// Start the download listeners and the queue. `manager` must be the one the
/// container's use cases hold: another would leave the downloads they start out
/// of the events the drawer shows.
///
/// Nothing is resumed here. The queue lives only in memory, so the sessions a
/// previous run left queued or part way were paused by the startup cleanup, and
/// the user resumes them.
pub(super) fn start(
    app_handle: &AppHandle,
    container: &Container,
    repository: Arc<dyn DownloadRepository>,
    manager: &Arc<dyn DownloadManager>,
    background: &BackgroundTasks,
) {
    let cancel = background.token();
    let event_bus = Arc::new(EventBus::new());

    let saga = Arc::new(
        DownloadSaga::new(
            Arc::clone(&event_bus),
            container.database().clone(),
            Arc::clone(container.core.downloaded_models()),
        )
        .with_settings(Arc::clone(container.settings_repository())),
    );
    let saga_cancel = cancel.clone();
    let saga_worker = supervise_cancellable("download_saga", cancel.clone(), move || {
        let saga = Arc::clone(&saga);
        let cancel = saga_cancel.clone();
        async move { saga.start(cancel).await }
    });

    // Not supervised: `start` consumes the bridge and takes the manager's one
    // event receiver, so a restarted bridge would find it gone and exit.
    let bridge = DownloadEventBridge::new(
        app_handle.clone(),
        Arc::clone(manager),
        repository,
        manager.subscribe_to_events(),
        Some(event_bus),
    );
    let bridge_cancel = cancel.clone();
    let bridge_worker = background.spawn(async move { bridge.start(bridge_cancel).await });

    app_handle.manage(BackgroundWorkers::new(
        std::iter::once(saga_worker).chain(bridge_worker).collect(),
    ));

    if let Some(wake) = manager.queue_notify() {
        background.spawn(start_waiting_downloads(Arc::clone(manager), wake, cancel));
    }
}

/// Start waiting downloads whenever `wake` says one may have a free slot, until
/// `cancel`. It has a task of its own because the event listener must not do
/// this: with the bounded event channel full, it would wait on its own sends.
async fn start_waiting_downloads(
    manager: Arc<dyn DownloadManager>,
    wake: Arc<Notify>,
    cancel: CancellationToken,
) {
    loop {
        // Register before draining, so a download queued or a slot freed
        // between the two is not missed.
        let notified = wake.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();

        let failed = match manager.process_pending_queue().await {
            Ok(()) => false,
            Err(error) => {
                tracing::warn!(%error, "Download queue promotion failed");
                true
            }
        };

        tokio::select! {
            biased;
            () = cancel.cancelled() => break,
            () = &mut notified => {}
            () = tokio::time::sleep(RETRY_BACKOFF), if failed => {}
        }
    }
}
