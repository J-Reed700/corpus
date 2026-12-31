//! Tauri commands for health checks, system statistics, and application version.

use crate::features::health::dto::HealthCheckResponseDto;
pub use crate::features::health::plugin::types::HealthStatus;
use crate::interfaces::di::states::HealthState;
use sourcework_core::application::contracts::system_stats::SystemStatsDto;

/// Returns application version string from Cargo.toml
///
/// This is a synchronous command returning a compile-time constant.
pub fn get_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// Health check implementation for gateway pattern
///
/// This async function is called directly by the gateway.
pub async fn health_check_impl(
    state: &HealthState,
) -> std::result::Result<HealthCheckResponseDto, String> {
    let llm_ready = state
        .loaded_models()
        .iter()
        .any(|model| model.degraded.is_none());

    state
        .health_check_use_case
        .execute(llm_ready)
        .await
        .map_err(|e| format!("Health check failed: {}", e))
}

/// System stats implementation for gateway pattern
///
/// This async function is called directly by the gateway.
pub async fn get_system_stats_impl(
    state: &HealthState,
) -> std::result::Result<SystemStatsDto, String> {
    state
        .get_system_stats_use_case
        .execute()
        .await
        .map_err(|e| format!("Stats collection failed: {}", e))
}
