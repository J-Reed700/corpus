//! Queue draining: promote pending downloads while concurrency slots are free.

use super::state::DownloadManagerService;
use super::task::send_terminal_event;
use sourcework_core::application::ports::download_manager::DownloadEvent;
use sourcework_core::domain::download::DownloadError;
use tracing::{debug, error, trace};

impl DownloadManagerService {
    pub(super) async fn process_queue(&self) -> Result<(), DownloadError> {
        loop {
            if self.shutdown.is_cancelled() {
                break;
            }
            if self.download_queue.read().await.is_empty() {
                break;
            }
            // Count all active downloads (not just Downloading state)
            let active_count = {
                let active = self.active_downloads.read().await;
                active.len()
            };

            if active_count >= self.max_concurrent_downloads {
                trace!(
                    active = active_count,
                    max = self.max_concurrent_downloads,
                    "Download queue processing stopped: max concurrent limit reached"
                );
                break;
            }

            let next_id = {
                let mut queue = self.download_queue.write().await;
                queue.pop_front()
            };

            match next_id {
                Some(id) => {
                    debug!(id = %id, "Starting download from queue");

                    // Don't propagate error - log it and continue processing remaining items
                    if let Err(e) = self.start_download_task(&id).await {
                        error!(
                            download_id = %id,
                            error = %e,
                            "Failed to start download task - marking as failed and continuing queue processing"
                        );
                        self.auth_tokens.write().await.remove(&id);

                        // Mark the download as failed in database since it was popped from queue
                        let message = format!("Failed to start: {}", e);
                        if let Ok(Some(mut session)) = self.repository.get(&id).await {
                            if let Err(fail_err) = session.fail(message.clone()) {
                                error!(
                                    download_id = %id,
                                    error = %fail_err,
                                    "Failed to mark download as failed"
                                );
                            } else if let Err(update_err) = self.repository.update(&session).await {
                                error!(
                                    download_id = %id,
                                    error = %update_err,
                                    "Failed to update download status in database"
                                );
                            } else {
                                // No worker ran, so nothing else announces it,
                                // and reconciliation waits for an announcement.
                                send_terminal_event(
                                    &self.event_tx,
                                    &self.shutdown,
                                    DownloadEvent::Failed {
                                        id: id.clone(),
                                        error: message,
                                    },
                                )
                                .await;
                            }
                        }

                        // Continue processing remaining items in queue
                        continue;
                    }
                }
                None => break,
            }
        }

        Ok(())
    }
}
