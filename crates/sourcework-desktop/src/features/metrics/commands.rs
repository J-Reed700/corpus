//! Tauri command for reading local application metrics snapshots.

use crate::features::metrics::dto::MetricsSnapshotDto;
use crate::interfaces::di::states::MetricsState;
use sourcework_core::shared::error::Result;
use tauri::State;

/// Returns a snapshot of local application counters and resource statistics.
pub async fn get_metrics(state: State<'_, MetricsState>) -> Result<MetricsSnapshotDto> {
    state.get_metrics_use_case.execute().await
}
