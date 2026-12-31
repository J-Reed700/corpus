//! Backup scheduler service.
//!
//! Runs scheduled backups using a simple interval-based scheduler.

use crate::adapter::{
    apply_local_backup_retention, auto_backup_file_name, latest_local_backup_timestamp,
    verify_backup_file, DEFAULT_LOCAL_BACKUP_KEEP_COUNT,
};
use crate::archive::config::ArchiveConfig;
use crate::archive::service::ArchiveService;
use crate::use_cases::CreateBackupUseCase;
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sourcework_core::application::ports::{BackupSchedulerPort, SettingsRepositoryPort};
use sourcework_core::shared::error::Result;
use sourcework_core::shared::runtime::background::BackgroundTasks;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{oneshot, Mutex};
use tokio::task::JoinHandle;
use tracing::{error, info, warn};

/// Minimum delay after startup before a scheduled backup or archive may run,
/// preventing `VACUUM INTO` or encrypted archive creation from thrashing disk
/// and SQLite during cold launch.
const STARTUP_GRACE: Duration = Duration::from_secs(120);

/// Minimum retry delay after a failed backup/archive attempt so a persistent
/// failure (full disk, disconnected drive) never spins the scheduler loop.
const FAILURE_RETRY_FLOOR: Duration = Duration::from_secs(60);

fn remaining_until_due(
    interval: Duration,
    last_run: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Duration {
    match last_run {
        Some(ts) => {
            let elapsed = now
                .signed_duration_since(ts)
                .to_std()
                .unwrap_or(Duration::ZERO);
            interval.saturating_sub(elapsed)
        }
        None => Duration::ZERO,
    }
}

fn failure_backoff(consecutive_failures: u32, interval: Duration) -> Duration {
    let floor = FAILURE_RETRY_FLOOR.min(interval);
    if consecutive_failures == 0 || floor.is_zero() {
        return Duration::ZERO;
    }
    let shift = consecutive_failures.saturating_sub(1).min(16);
    let factor = 1u32 << shift;
    floor.saturating_mul(factor).min(interval)
}

/// Schedule state of a single periodic backup job (local snapshot or off-device archive).
#[derive(Debug, Clone, Copy)]
pub(crate) struct JobScheduleState {
    pub enabled: bool,
    pub last_run: Option<DateTime<Utc>>,
    pub consecutive_failures: u32,
}

impl JobScheduleState {
    fn delay_until_next(&self, interval: Duration, now: DateTime<Utc>) -> Duration {
        let remaining = remaining_until_due(interval, self.last_run, now);
        if self.consecutive_failures > 0 {
            remaining.max(failure_backoff(self.consecutive_failures, interval))
        } else {
            remaining
        }
    }
}

/// Compute how long to wait before the first scheduled tick given the latest
/// known backup/archive states and the configured `interval`.
///
/// Always delays by at least `startup_grace.min(interval)` so cold launches
/// never fire a backup synchronously at `t = 0`.
pub(crate) fn compute_initial_delay(
    interval: Duration,
    local: JobScheduleState,
    archive: JobScheduleState,
    now: DateTime<Utc>,
    startup_grace: Duration,
) -> Duration {
    let grace = startup_grace.min(interval);
    let next_due = compute_next_delay(interval, local, archive, now);
    next_due.max(grace)
}

/// Compute how long to sleep until the next scheduled tick given the latest
/// known backup/archive states.
///
/// Recomputed after every tick from `min(remaining_local, remaining_archive)`
/// (with a bounded backoff floor for failing jobs) so staggered local-backup
/// and off-device-archive schedules never drift by up to ~2× `interval`.
pub(crate) fn compute_next_delay(
    interval: Duration,
    local: JobScheduleState,
    archive: JobScheduleState,
    now: DateTime<Utc>,
) -> Duration {
    match (local.enabled, archive.enabled) {
        (true, true) => local
            .delay_until_next(interval, now)
            .min(archive.delay_until_next(interval, now)),
        (true, false) => local.delay_until_next(interval, now),
        (false, true) => archive.delay_until_next(interval, now),
        (false, false) => interval,
    }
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
    /// The latest ticker. Kept after a stop, since it may still be finishing a
    /// backup that the next ticker has to wait for.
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
        let previous = state.handle.take();

        let (shutdown_tx, mut shutdown_rx) = oneshot::channel();
        let create_backup_use_case = self.create_backup_use_case.clone();
        let settings_repo = self.settings_repo.clone();
        let archive_service = self.archive_service.clone();
        let cancel = self.background.token();

        let handle = self.background.spawn(async move {
            // A backup that is already running is left to finish, so two never
            // overlap. The wait is here and not in `start`, or changing a
            // setting would hang until that backup is done.
            if let Some(previous) = previous {
                if let Err(err) = previous.await {
                    warn!(error = %err, "Previous backup scheduler task exited abnormally");
                }
            }
            if cancel.is_cancelled()
                || !matches!(
                    shutdown_rx.try_recv(),
                    Err(tokio::sync::oneshot::error::TryRecvError::Empty)
                )
            {
                return;
            }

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
                JobScheduleState {
                    enabled: local_enabled,
                    last_run: last_local,
                    consecutive_failures: 0,
                },
                JobScheduleState {
                    enabled: archive_enabled,
                    last_run: last_archive,
                    consecutive_failures: 0,
                },
                Utc::now(),
                STARTUP_GRACE,
            );
            info!(
                delay_secs = initial_delay.as_secs(),
                interval_secs = interval.as_secs(),
                "Backup scheduler armed with startup grace"
            );

            let mut next_delay = initial_delay;
            let mut consecutive_failures: u32 = 0;
            let mut archive_failures: u32 = 0;
            let mut settings_failures: u32 = 0;
            // Small jitter tolerance so a timer firing milliseconds early still runs.
            let due_tolerance = Duration::from_secs(5).min(interval / 4);
            loop {
                tokio::select! {
                    biased;
                    _ = &mut shutdown_rx => {
                        break;
                    }
                    _ = cancel.cancelled() => {
                        break;
                    }
                    _ = tokio::time::sleep(next_delay) => {
                        let settings = match settings_repo.get_all().await {
                            Ok(settings) => {
                                settings_failures = 0;
                                settings
                            }
                            Err(e) => {
                                settings_failures = settings_failures.saturating_add(1);
                                warn!("Failed to read settings for auto-backup: {}", e);
                                next_delay = failure_backoff(settings_failures, interval);
                                continue;
                            }
                        };
                        let now = Utc::now();
                        let local_enabled = settings.backup.auto_backup_enabled;

                        // The local snapshot and the off-device archive are
                        // independent jobs on one loop: either can be on
                        // without the other.
                        if local_enabled
                            && is_job_due(interval, last_local, now, due_tolerance)
                        {
                            let backup_dir = resolve_local_backup_dir(
                                &app_data_dir,
                                &settings.backup.backup_path,
                            );
                            let backup_path = backup_dir.join(auto_backup_file_name(now));

                            match create_backup_use_case.execute(Some(backup_path)).await {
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
                                    // Older snapshots are given up only for
                                    // one that opens and checks out.
                                    let written = Path::new(&result.backup_path);
                                    match verify_backup_file(written).await {
                                        Ok(()) => {
                                            let rotated = apply_local_backup_retention(
                                                &backup_dir,
                                                DEFAULT_LOCAL_BACKUP_KEEP_COUNT,
                                                settings.backup.backup_retention_days,
                                            )
                                            .await;
                                            if rotated > 0 {
                                                info!(rotated, "Rotated older local backups");
                                            }
                                        }
                                        Err(error) => error!(
                                            %error,
                                            "Auto-backup failed its check; older backups are kept"
                                        ),
                                    }
                                }
                                Err(e) => {
                                    consecutive_failures = consecutive_failures.saturating_add(1);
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
                        let archive_enabled = archive_service.is_active().await;
                        if archive_enabled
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
                                    archive_failures = archive_failures.saturating_add(1);
                                    error!(
                                        consecutive_failures = archive_failures,
                                        error = %e,
                                        "Off-device backup failed; NO BACKUPS ARE BEING CREATED"
                                    );
                                }
                            }
                        }

                        next_delay = compute_next_delay(
                            interval,
                            JobScheduleState {
                                enabled: local_enabled,
                                last_run: last_local,
                                consecutive_failures,
                            },
                            JobScheduleState {
                                enabled: archive_enabled,
                                last_run: last_archive,
                                consecutive_failures: archive_failures,
                            },
                            Utc::now(),
                        );
                    }
                }
            }
        });

        state.shutdown_tx = Some(shutdown_tx);
        state.handle = handle;
        Ok(())
    }

    /// Stops further backups. One that is already running finishes on its own.
    pub async fn stop(&self) -> Result<()> {
        let mut state = self.state.lock().await;

        if let Some(shutdown) = state.shutdown_tx.take() {
            let _ = shutdown.send(());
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

    fn job(enabled: bool, last_run: Option<DateTime<Utc>>, failures: u32) -> JobScheduleState {
        JobScheduleState {
            enabled,
            last_run,
            consecutive_failures: failures,
        }
    }

    #[test]
    fn initial_delay_respects_startup_grace_and_recent_backup_remaining_time() {
        let now = Utc::now();
        let daily = Duration::from_secs(24 * 60 * 60);
        let grace = Duration::from_secs(120);

        // No prior backups -> waits STARTUP_GRACE, never t = 0.
        assert_eq!(
            compute_initial_delay(daily, job(true, None, 0), job(false, None, 0), now, grace),
            grace
        );

        // Local backup ran 2 hours ago -> waits ~22 hours.
        let two_hours_ago = now - chrono::Duration::hours(2);
        let delay = compute_initial_delay(
            daily,
            job(true, Some(two_hours_ago), 0),
            job(false, None, 0),
            now,
            grace,
        );
        assert_eq!(delay, Duration::from_secs(22 * 60 * 60));

        // Local backup is overdue (30 hours ago) -> waits STARTUP_GRACE (not 0).
        let overdue = now - chrono::Duration::hours(30);
        assert_eq!(
            compute_initial_delay(
                daily,
                job(true, Some(overdue), 0),
                job(false, None, 0),
                now,
                grace,
            ),
            grace
        );

        // Both enabled: local ran 1h ago, archive ran 20h ago -> schedules for archive (~4h).
        let one_hour_ago = now - chrono::Duration::hours(1);
        let twenty_hours_ago = now - chrono::Duration::hours(20);
        assert_eq!(
            compute_initial_delay(
                daily,
                job(true, Some(one_hour_ago), 0),
                job(true, Some(twenty_hours_ago), 0),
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

    #[test]
    fn next_delay_tracks_staggered_schedules_and_backs_off_failures() {
        let t0 = Utc::now();
        let daily = Duration::from_secs(24 * 60 * 60);
        let grace = Duration::from_secs(120);

        // Archive due in 10m (last ran 23h50m ago), local due in 20m (last ran 23h40m ago).
        let last_archive = Some(t0 - chrono::Duration::minutes(24 * 60 - 10));
        let last_local = Some(t0 - chrono::Duration::minutes(24 * 60 - 20));

        assert_eq!(
            compute_initial_delay(
                daily,
                job(true, last_local, 0),
                job(true, last_archive, 0),
                t0,
                grace,
            ),
            Duration::from_secs(10 * 60)
        );

        // 10m later, archive runs and updates `last_archive = Some(t_archive)`.
        // Next computed delay must be ~10m (for local), NOT 24h.
        let t_archive = t0 + chrono::Duration::minutes(10);
        let next = compute_next_delay(
            daily,
            job(true, last_local, 0),
            job(true, Some(t_archive), 0),
            t_archive,
        );
        assert_eq!(next, Duration::from_secs(10 * 60));

        // 10m after that, local runs -> next delay tracks archive (~23h50m).
        let t_local = t_archive + chrono::Duration::minutes(10);
        let after_local = compute_next_delay(
            daily,
            job(true, Some(t_local), 0),
            job(true, Some(t_archive), 0),
            t_local,
        );
        assert_eq!(after_local, Duration::from_secs((24 * 60 - 10) * 60));

        // Failed overdue job backs off by at least FAILURE_RETRY_FLOOR instead of spinning at 0.
        let failed_delay = compute_next_delay(
            daily,
            job(true, None, 1),
            job(false, None, 0),
            t_local,
        );
        assert_eq!(failed_delay, FAILURE_RETRY_FLOOR);
        let failed_twice = compute_next_delay(
            daily,
            job(true, None, 2),
            job(false, None, 0),
            t_local,
        );
        assert_eq!(failed_twice, FAILURE_RETRY_FLOOR * 2);
    }
}
