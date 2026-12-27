//! Backup scheduler service.
//!
//! Runs scheduled backups using a simple interval-based scheduler.

use crate::features::backup::adapter::{
    apply_local_backup_retention, latest_local_backup_timestamp, DEFAULT_LOCAL_BACKUP_KEEP_COUNT,
};
use crate::features::backup::archive::config::ArchiveConfig;
use crate::features::backup::archive::service::ArchiveService;
use crate::features::backup::use_cases::CreateBackupUseCase;
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use lattice_core::application::ports::{BackupSchedulerPort, SettingsRepositoryPort};
use lattice_core::shared::error::Result;
use lattice_core::shared::runtime::background::BackgroundTasks;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{oneshot, Mutex};
use tokio::task::JoinHandle;
use tokio::time::{Instant, MissedTickBehavior};
use tracing::{error, info, warn};

/// Minimum delay after startup before a scheduled backup or archive may run,
/// preventing `VACUUM INTO` or encrypted archive creation from thrashing disk
/// and SQLite during cold launch.
const STARTUP_GRACE: Duration = Duration::from_secs(120);

/// Compute how long to wait before the first scheduled tick given the latest
/// known backup/archive timestamps and the configured `interval`.
///
/// Always delays by at least `startup_grace.min(interval)` so cold launches
/// never fire a backup synchronously at `t = 0`.
pub(crate) fn compute_initial_delay(
    interval: Duration,
    last_local: Option<DateTime<Utc>>,
    last_archive: Option<DateTime<Utc>>,
    local_enabled: bool,
    archive_enabled: bool,
    now: DateTime<Utc>,
    startup_grace: Duration,
) -> Duration {
    let grace = startup_grace.min(interval);
    let remaining_for = |last: Option<DateTime<Utc>>| -> Duration {
        match last {
            Some(ts) => {
                let elapsed = now
                    .signed_duration_since(ts)
                    .to_std()
                    .unwrap_or(Duration::ZERO);
                interval.saturating_sub(elapsed)
            }
            None => Duration::ZERO,
        }
    };

    let next_due = match (local_enabled, archive_enabled) {
        (true, true) => remaining_for(last_local).min(remaining_for(last_archive)),
        (true, false) => remaining_for(last_local),
        (false, true) => remaining_for(last_archive),
        (false, false) => interval,
    };

    next_due.max(grace)
}

/// Whether a job whose most recent run was at `last_run` is due on this tick.
fn is_job_due(
    interval: Duration,
    last_run: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
    grace_tolerance: Duration,
) -> bool {
    let Some(ts) = last_run else {
        return true;
    };
    let elapsed = now
        .signed_duration_since(ts)
        .to_std()
        .unwrap_or(Duration::ZERO);
    elapsed.saturating_add(grace_tolerance) >= interval
}

fn resolve_local_backup_dir(app_data_dir: &Path, configured_path: &str) -> PathBuf {
    let trimmed = configured_path.trim();
    if trimmed.is_empty() {
        app_data_dir.join("backups")
    } else {
        PathBuf::from(trimmed)
    }
}

async fn latest_archive_timestamp(app_data_dir: &Path) -> Option<DateTime<Utc>> {
    let config = ArchiveConfig::load(app_data_dir).await.ok()??;
    let last = config.last_success?;
    DateTime::parse_from_rfc3339(&last.created_at)
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
}

#[derive(Default)]
struct SchedulerState {
    shutdown_tx: Option<oneshot::Sender<()>>,
    handle: Option<JoinHandle<()>>,
}

pub struct BackupScheduler {
    create_backup_use_case: Arc<CreateBackupUseCase>,
    settings_repo: Arc<dyn SettingsRepositoryPort>,
    /// Off-device archives ride the same tick as the local snapshot. They are
    /// a separate job with a separate failure counter: a full cloud drive
    /// must not make the local backup look broken, and vice versa.
    archive_service: Arc<ArchiveService>,
    state: Mutex<SchedulerState>,
    /// Where the ticker runs, so shutdown stops it between backups.
    background: Arc<BackgroundTasks>,
}

impl BackupScheduler {
    pub fn new(
        create_backup_use_case: Arc<CreateBackupUseCase>,
        settings_repo: Arc<dyn SettingsRepositoryPort>,
        archive_service: Arc<ArchiveService>,
        background: Arc<BackgroundTasks>,
    ) -> Self {
        Self {
            create_backup_use_case,
            settings_repo,
            archive_service,
            state: Mutex::new(SchedulerState::default()),
            background,
        }
    }

    pub async fn start(&self, interval: Duration) -> Result<()> {
        let mut state = self.state.lock().await;

        if let Some(shutdown) = state.shutdown_tx.take() {
            let _ = shutdown.send(());
        }
        if let Some(handle) = state.handle.take() {
            handle.abort();
        }

        let (shutdown_tx, mut shutdown_rx) = oneshot::channel();
        let create_backup_use_case = self.create_backup_use_case.clone();
        let settings_repo = self.settings_repo.clone();
        let archive_service = self.archive_service.clone();
        let cancel = self.background.token();

        let handle = self.background.spawn(async move {
            let initial_settings = settings_repo.get_all().await.ok();
            let local_enabled = initial_settings
                .as_ref()
                .is_some_and(|s| s.backup.auto_backup_enabled);
            let archive_enabled = archive_service.is_active().await;
            let app_data_dir = archive_service.app_data_dir().to_path_buf();

            let mut last_local = if local_enabled {
                let configured = initial_settings
                    .as_ref()
                    .map(|s| s.backup.backup_path.as_str())
                    .unwrap_or("");
                let backup_dir = resolve_local_backup_dir(&app_data_dir, configured);
                latest_local_backup_timestamp(&backup_dir).await
            } else {
                None
            };
            let mut last_archive = if archive_enabled {
                latest_archive_timestamp(&app_data_dir).await
            } else {
                None
            };

            let initial_delay = compute_initial_delay(
                interval,
                last_local,
                last_archive,
                local_enabled,
                archive_enabled,
                Utc::now(),
                STARTUP_GRACE,
            );
            info!(
                delay_secs = initial_delay.as_secs(),
                interval_secs = interval.as_secs(),
                "Backup scheduler armed with startup grace"
            );

            let mut ticker = tokio::time::interval_at(Instant::now() + initial_delay, interval);
            ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
            let mut consecutive_failures: u32 = 0;
            let mut archive_failures: u32 = 0;
            // Small jitter tolerance so a timer firing milliseconds early still runs.
            let due_tolerance = Duration::from_secs(5).min(interval / 4);
            loop {
                tokio::select! {
                    _ = ticker.tick() => {
                        let settings = match settings_repo.get_all().await {
                            Ok(settings) => settings,
                            Err(e) => {
                                warn!("Failed to read settings for auto-backup: {}", e);
                                continue;
                            }
                        };
                        let now = Utc::now();

                        // The local snapshot and the off-device archive are
                        // independent jobs on one ticker: either can be on
                        // without the other.
                        if settings.backup.auto_backup_enabled
                            && is_job_due(interval, last_local, now, due_tolerance)
                        {
                            let backup_path = if settings.backup.backup_path.is_empty() {
                                None
                            } else {
                                Some(PathBuf::from(&settings.backup.backup_path))
                            };
                            let backup_dir = resolve_local_backup_dir(
                                &app_data_dir,
                                &settings.backup.backup_path,
                            );

                            match create_backup_use_case.execute(backup_path).await {
                                Ok(result) => {
                                    last_local = Some(Utc::now());
                                    if consecutive_failures > 0 {
                                        info!(
                                            recovered_after = consecutive_failures,
                                            "Auto-backup recovered after repeated failures"
                                        );
                                    }
                                    consecutive_failures = 0;
                                    info!(backup_path = %result.backup_path, "Auto-backup completed");
                                    let rotated = apply_local_backup_retention(
                                        &backup_dir,
                                        DEFAULT_LOCAL_BACKUP_KEEP_COUNT,
                                        Some(settings.backup.backup_retention_days),
                                    )
                                    .await;
                                    if rotated > 0 {
                                        info!(rotated, "Rotated older local backup snapshots");
                                    }
                                }
                                Err(e) => {
                                    consecutive_failures += 1;
                                    // A backup job that fails every tick is the
                                    // worst kind of failure: the user believes
                                    // they are protected and are not. Make the
                                    // repetition impossible to miss in the log.
                                    error!(
                                        consecutive_failures,
                                        error = %e,
                                        "Auto-backup failed; NO BACKUPS ARE BEING CREATED"
                                    );
                                }
                            }
                        }

                        // The archive runs whether or not the local snapshot
                        // succeeded: the two protect against different
                        // failures, and a local disk that is too full for a
                        // snapshot is exactly when the off-device copy matters.
                        if archive_service.is_active().await
                            && is_job_due(interval, last_archive, now, due_tolerance)
                        {
                            match archive_service.create_now().await {
                                Ok(run) => {
                                    last_archive = Some(run.created_at);
                                    if archive_failures > 0 {
                                        info!(
                                            recovered_after = archive_failures,
                                            "Off-device backup recovered after repeated failures"
                                        );
                                    }
                                    archive_failures = 0;
                                    info!(
                                        path = %run.path.display(),
                                        size = run.size,
                                        duration_ms = run.duration_ms,
                                        "Off-device backup archive written"
                                    );
                                }
                                Err(e) => {
                                    archive_failures += 1;
                                    error!(
                                        consecutive_failures = archive_failures,
                                        error = %e,
                                        "Off-device backup failed; NO BACKUPS ARE BEING CREATED"
                                    );
                                }
                            }
                        }
                    }
                    _ = &mut shutdown_rx => {
                        break;
                    }
                    _ = cancel.cancelled() => {
                        break;
                    }
                }
            }
        });

        state.shutdown_tx = Some(shutdown_tx);
        state.handle = handle;
        Ok(())
    }

    pub async fn stop(&self) -> Result<()> {
        let mut state = self.state.lock().await;

        if let Some(shutdown) = state.shutdown_tx.take() {
            let _ = shutdown.send(());
        }
        if let Some(handle) = state.handle.take() {
            handle.abort();
        }

        Ok(())
    }
}

#[async_trait]
impl BackupSchedulerPort for BackupScheduler {
    async fn start(&self, interval: Duration) -> Result<()> {
        BackupScheduler::start(self, interval).await
    }

    async fn stop(&self) -> Result<()> {
        BackupScheduler::stop(self).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_delay_respects_startup_grace_and_recent_backup_remaining_time() {
        let now = Utc::now();
        let daily = Duration::from_secs(24 * 60 * 60);
        let grace = Duration::from_secs(120);

        // No prior backups -> waits STARTUP_GRACE, never t = 0.
        assert_eq!(
            compute_initial_delay(daily, None, None, true, false, now, grace),
            grace
        );

        // Local backup ran 2 hours ago -> waits ~22 hours.
        let two_hours_ago = now - chrono::Duration::hours(2);
        let delay =
            compute_initial_delay(daily, Some(two_hours_ago), None, true, false, now, grace);
        assert_eq!(delay, Duration::from_secs(22 * 60 * 60));

        // Local backup is overdue (30 hours ago) -> waits STARTUP_GRACE (not 0).
        let overdue = now - chrono::Duration::hours(30);
        assert_eq!(
            compute_initial_delay(daily, Some(overdue), None, true, false, now, grace),
            grace
        );

        // Both enabled: local ran 1h ago, archive ran 20h ago -> schedules for archive (~4h).
        let one_hour_ago = now - chrono::Duration::hours(1);
        let twenty_hours_ago = now - chrono::Duration::hours(20);
        assert_eq!(
            compute_initial_delay(
                daily,
                Some(one_hour_ago),
                Some(twenty_hours_ago),
                true,
                true,
                now,
                grace,
            ),
            Duration::from_secs(4 * 60 * 60)
        );
    }

    #[test]
    fn is_job_due_skips_recently_completed_jobs() {
        let now = Utc::now();
        let daily = Duration::from_secs(24 * 60 * 60);
        let tol = Duration::from_secs(5);

        assert!(is_job_due(daily, None, now, tol));
        assert!(!is_job_due(
            daily,
            Some(now - chrono::Duration::hours(1)),
            now,
            tol
        ));
        assert!(is_job_due(
            daily,
            Some(now - chrono::Duration::hours(24)),
            now,
            tol
        ));
    }
}
