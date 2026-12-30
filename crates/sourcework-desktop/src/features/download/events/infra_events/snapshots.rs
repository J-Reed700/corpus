//! Turning download-manager events into the single-file and batch snapshots the UI shows.

use sourcework_core::application::ports::download_manager::DownloadEvent as ManagerEvent;
use sourcework_core::domain::download::snapshot::{
    BatchSnapshot, DownloadStatus, SingleFileSnapshot,
};
use sourcework_core::domain::download::DownloadSession;
use sourcework_core::shared::error::{AppError, Result};

use super::{DownloadEvent, DownloadEventBridge};

impl DownloadEventBridge {
    /// The state to show after `event`: the whole model when its files are
    /// downloaded together, otherwise the one file.
    pub(super) async fn convert_event(&self, event: ManagerEvent) -> Result<DownloadEvent> {
        let id = session_id(&event);
        let session = self
            .repository
            .get(id)
            .await
            .map_err(|e| AppError::Database(format!("Failed to fetch session: {}", e)))?
            .ok_or_else(|| AppError::NotFound(format!("Session {} not found", id)))?;
        Ok(match self.batch_with(&session).await? {
            Some(batch) => DownloadEvent::from_batch(batch),
            None => DownloadEvent::from_single(single_file_snapshot(event, &session)),
        })
    }

    /// Every file of the model `session` belongs to, unless it's the only one.
    async fn batch_with(&self, session: &DownloadSession) -> Result<Option<BatchSnapshot>> {
        let Some(model_id) = session.model_id() else {
            return Ok(None);
        };
        let mut files = self
            .repository
            .list()
            .await
            .map_err(|e| AppError::Database(format!("Failed to list sessions: {}", e)))?;
        files.retain(|file| file.model_id() == Some(model_id));
        if files.len() < 2 {
            return Ok(None);
        }
        build_batch_snapshot_from_sessions(model_id, &files).map(Some)
    }
}

fn session_id(event: &ManagerEvent) -> &str {
    match event {
        ManagerEvent::Started { id }
        | ManagerEvent::Progress { id, .. }
        | ManagerEvent::Paused { id }
        | ManagerEvent::Resumed { id }
        | ManagerEvent::Completed { id }
        | ManagerEvent::Failed { id, .. }
        | ManagerEvent::Cancelled { id } => id,
    }
}

/// One file's state after `event`.
pub(super) fn single_file_snapshot(
    event: ManagerEvent,
    session: &DownloadSession,
) -> SingleFileSnapshot {
    let total_bytes = session.progress().total_bytes();
    let error_message = session.error_message().map(str::to_string);
    match event {
        ManagerEvent::Started { .. } => SingleFileSnapshot {
            bytes_downloaded: 0,
            percentage: Some(0.0),
            ..at_rest(session, DownloadStatus::Pending)
        },
        ManagerEvent::Progress {
            bytes_downloaded,
            bytes_per_second,
            ..
        } => SingleFileSnapshot {
            bytes_downloaded,
            bytes_per_second: bytes_per_second as u64,
            percentage: percentage(bytes_downloaded, total_bytes),
            eta_seconds: total_bytes
                .filter(|total| bytes_per_second > 0.0 && *total > bytes_downloaded)
                .map(|total| ((total - bytes_downloaded) as f64 / bytes_per_second) as u64),
            ..at_rest(session, DownloadStatus::Downloading)
        },
        ManagerEvent::Paused { .. } => at_rest(session, DownloadStatus::Paused),
        ManagerEvent::Resumed { .. } => {
            let status = status_for(session.state());
            SingleFileSnapshot {
                error_message: error_message.filter(|_| matches!(status, DownloadStatus::Error)),
                ..at_rest(session, status)
            }
        }
        ManagerEvent::Completed { .. } => SingleFileSnapshot {
            bytes_downloaded: total_bytes.unwrap_or(0),
            percentage: total_bytes.map(|_| 100.0),
            ..at_rest(session, DownloadStatus::Completed)
        },
        ManagerEvent::Failed { error, .. } => SingleFileSnapshot {
            error_message: error_message.or(Some(error)),
            ..at_rest(session, DownloadStatus::Error)
        },
        ManagerEvent::Cancelled { .. } => at_rest(session, DownloadStatus::Cancelled),
    }
}

/// `session` as it was last saved, with nothing arriving.
fn at_rest(session: &DownloadSession, status: DownloadStatus) -> SingleFileSnapshot {
    let bytes_downloaded = session.progress().bytes_downloaded();
    let total_bytes = session.progress().total_bytes();
    SingleFileSnapshot {
        id: session.id().to_string(),
        filename: session
            .destination()
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown")
            .to_string(),
        destination: session.destination().to_string_lossy().to_string(),
        model_id: session.model_id().map(str::to_string),
        model_name: session.model_name().map(str::to_string),
        bytes_downloaded,
        total_bytes,
        bytes_per_second: 0,
        percentage: percentage(bytes_downloaded, total_bytes),
        eta_seconds: None,
        status,
        error_message: None,
    }
}

fn percentage(bytes_downloaded: u64, total_bytes: Option<u64>) -> Option<f64> {
    total_bytes
        .filter(|total| *total > 0)
        .map(|total| (bytes_downloaded as f64 / total as f64) * 100.0)
}

/// Aggregate sessions sharing a `model_id` into a [`BatchSnapshot`], giving
/// active and failed states precedence (`Downloading > Error > Paused > Pending > Cancelled > Completed`).
pub(super) fn build_batch_snapshot_from_sessions(
    model_id: &str,
    model_sessions: &[DownloadSession],
) -> Result<BatchSnapshot> {
    use sourcework_core::domain::download::snapshot::{FileSnapshot, FileStatus};
    use sourcework_core::domain::download::DownloadState;

    if model_sessions.is_empty() {
        return Err(AppError::NotFound(format!(
            "No sessions found for model {}",
            model_id
        )));
    }

    let model_name = model_sessions
        .first()
        .and_then(|s| s.model_name())
        .unwrap_or("Unknown Model")
        .to_string();

    let mut files = Vec::new();
    let mut aggregate_bytes_downloaded = 0u64;
    let mut aggregate_total_bytes = 0u64;
    let mut aggregate_bytes_per_second = 0.0;
    let mut completed_files = 0usize;

    for session in model_sessions {
        // The path inside the model, not the bare file name: a sentence-
        // transformers model has a `config.json` and a `1_Pooling/config.json`,
        // and the frontend keys a row by this.
        let filename = session
            .model_file_name()
            .or_else(|| session.destination().file_name().and_then(|n| n.to_str()))
            .unwrap_or("unknown")
            .to_string();

        let file_status = match session.state() {
            DownloadState::Pending => FileStatus::Pending,
            DownloadState::Downloading => FileStatus::Downloading,
            DownloadState::Completed => {
                completed_files += 1;
                FileStatus::Completed
            }
            DownloadState::Failed => FileStatus::Error,
            DownloadState::Cancelled => FileStatus::Cancelled,
            DownloadState::Paused => FileStatus::Paused,
        };

        files.push(FileSnapshot {
            id: session.id().to_string(),
            filename,
            bytes_downloaded: session.progress().bytes_downloaded(),
            total_bytes: session.progress().total_bytes().unwrap_or(0),
            status: file_status,
            error_message: session.error_message().map(str::to_string),
        });

        aggregate_bytes_downloaded += session.progress().bytes_downloaded();
        aggregate_total_bytes += session.progress().total_bytes().unwrap_or(0);
        aggregate_bytes_per_second += session.progress().bytes_per_second();
    }

    let overall_status = if model_sessions
        .iter()
        .any(|s| s.state() == &DownloadState::Downloading)
    {
        DownloadStatus::Downloading
    } else if model_sessions
        .iter()
        .any(|s| s.state() == &DownloadState::Failed)
    {
        DownloadStatus::Error
    } else if model_sessions
        .iter()
        .any(|s| s.state() == &DownloadState::Paused)
    {
        DownloadStatus::Paused
    } else if model_sessions
        .iter()
        .any(|s| s.state() == &DownloadState::Pending)
    {
        DownloadStatus::Pending
    } else if model_sessions
        .iter()
        .any(|s| s.state() == &DownloadState::Cancelled)
    {
        DownloadStatus::Cancelled
    } else {
        DownloadStatus::Completed
    };

    let aggregate_percentage = if aggregate_total_bytes > 0 {
        (aggregate_bytes_downloaded as f64 / aggregate_total_bytes as f64) * 100.0
    } else {
        0.0
    };

    let aggregate_eta_seconds =
        if aggregate_bytes_per_second > 0.0 && aggregate_total_bytes > aggregate_bytes_downloaded {
            Some(
                ((aggregate_total_bytes - aggregate_bytes_downloaded) as f64
                    / aggregate_bytes_per_second) as u64,
            )
        } else {
            None
        };

    Ok(BatchSnapshot {
        id: model_id.to_string(),
        group_name: model_name,
        files,
        total_files: model_sessions.len() as u32,
        completed_files: completed_files as u32,
        aggregate_bytes_downloaded,
        aggregate_total_bytes,
        aggregate_bytes_per_second: aggregate_bytes_per_second as u64,
        aggregate_percentage,
        aggregate_eta_seconds,
        status: overall_status,
    })
}

/// The wire status for a session's state, so an event reports what the row
/// says (a resumed download waiting for a slot is `pending`, not `downloading`).
fn status_for(state: &sourcework_core::domain::download::DownloadState) -> DownloadStatus {
    use sourcework_core::domain::download::DownloadState;
    match state {
        DownloadState::Pending => DownloadStatus::Pending,
        DownloadState::Downloading => DownloadStatus::Downloading,
        DownloadState::Paused => DownloadStatus::Paused,
        DownloadState::Completed => DownloadStatus::Completed,
        DownloadState::Failed => DownloadStatus::Error,
        DownloadState::Cancelled => DownloadStatus::Cancelled,
    }
}

#[cfg(test)]
mod status_tests {
    use super::*;
    use sourcework_core::domain::download::DownloadState;

    #[test]
    fn a_resumed_session_waiting_for_a_slot_reports_pending() {
        assert!(matches!(
            status_for(&DownloadState::Pending),
            DownloadStatus::Pending
        ));
        assert!(matches!(
            status_for(&DownloadState::Downloading),
            DownloadStatus::Downloading
        ));
    }
}
