//! Tauri commands for checking GitHub Releases for updates and reading current version info.

use crate::features::updates::dto::{UpdateInfoDto, VersionInfoDto};
use crate::interfaces::di::states::UpdatesState;
use sourcework_core::shared::error::Result;
use tauri::State;

/// Checks for available application updates
///
/// Queries GitHub releases API to determine if a newer version is available. Returns
/// update information including version, download URL, and release notes.
///
/// # Update Detection Logic
///
/// 1. Query GitHub API for latest release
/// 2. Parse semantic version (major.minor.patch)
/// 3. Compare with current version (from Cargo.toml)
/// 4. Return `available: true` if newer version exists
///
/// # Architecture
///
/// Thin controller delegating to `CheckForUpdatesUseCase` (DDD pattern)
pub async fn check_for_updates(state: State<'_, UpdatesState>) -> Result<UpdateInfoDto> {
    state.check_for_updates_use_case.execute().await
}

/// Returns detailed current version information
///
/// Retrieves version metadata including semantic version, build date (if available),
/// and commit hash (if available). Used for displaying version details in UI and
/// troubleshooting.
///
/// # Version Information
///
/// - **version**: Semantic version string (`major.minor.patch`, with `-r<rev>` for CI release builds)
/// - **buildDate**: Optional build/commit ISO-8601 timestamp embedded at build time
/// - **commitHash**: Optional short git commit SHA embedded at build time
///
/// # Architecture
///
/// Thin controller delegating to `GetCurrentVersionUseCase` (DDD pattern)
pub async fn get_version_info(state: State<'_, UpdatesState>) -> Result<VersionInfoDto> {
    state.get_version_info_use_case.execute().await
}

/// Check for updates implementation for gateway pattern
///
/// This async function is called directly by the gateway adapter.
/// Takes `&UpdatesState` instead of `State<'_, UpdatesState>`.
pub async fn check_for_updates_impl(state: &UpdatesState) -> Result<UpdateInfoDto> {
    state.check_for_updates_use_case.execute().await
}

/// Get version info implementation for gateway pattern
///
/// This async function is called directly by the gateway adapter.
/// Takes `&UpdatesState` instead of `State<'_, UpdatesState>`.
pub async fn get_version_info_impl(state: &UpdatesState) -> Result<VersionInfoDto> {
    state.get_version_info_use_case.execute().await
}
