//! Backup Adapter Implementation
//!
//! Implements BackupPort for SQLite database backup and restore.
//!
//! # Features
//! - Create backups using SQLite's backup API
//! - Restore from backup files
//! - List backups in a directory
//! - Include metadata (version, file count, size)
//!
//! # Safety
//! - Uses online backup (database remains available during backup)
//! - Validates backup integrity before restore
//! - Creates timestamped backup files

use super::database_repository;
use crate::infrastructure::persistence::database::open_to_read;
use async_trait::async_trait;
use chrono::Utc;
use lattice_core::application::ports::backup_port::{BackupInfoData, BackupPort};
use lattice_core::shared::error::{AppError, Result};
use lattice_core::shared::path_safety::{single_file_name, PathUnsafe};
use lattice_core::shared::persistence::Database;
#[cfg(test)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use tracing::{error, info, warn};

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Default number of automatic local `recall_backup_*.db` snapshots to retain,
/// matching `archive::config::DEFAULT_KEEP_COUNT`.
pub const DEFAULT_LOCAL_BACKUP_KEEP_COUNT: usize = 5;

/// Default age after which `lattice.db.pre_restore` is reclaimed once healthy
/// launches have succeeded.
pub const PRE_RESTORE_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Default age after which quarantined `lattice.corrupted-*.bak` copies (and
/// their `-wal`/`-shm` sidecars) are reclaimed.
pub const CORRUPTED_DB_BAK_MAX_AGE: Duration = Duration::from_secs(14 * 24 * 60 * 60);

/// Whether `name` is an automatically generated local backup snapshot
/// (`recall_backup_YYYYMMDD_HHMMSS.db`). Custom user-named `.db` files return
/// `false` so local retention never deletes manually named snapshots.
pub fn is_auto_local_backup_name(name: &str) -> bool {
    parse_local_backup_timestamp(name).is_some()
}

/// Parse the UTC timestamp embedded in `recall_backup_YYYYMMDD_HHMMSS.db`.
pub fn parse_local_backup_timestamp(name: &str) -> Option<chrono::DateTime<Utc>> {
    let stem = name.strip_prefix("recall_backup_")?.strip_suffix(".db")?;
    let naive = chrono::NaiveDateTime::parse_from_str(stem, "%Y%m%d_%H%M%S").ok()?;
    Some(naive.and_utc())
}

/// Return the timestamp of the newest local `recall_backup_*.db` in `backup_dir`,
/// if any exists.
pub async fn latest_local_backup_timestamp(backup_dir: &Path) -> Option<chrono::DateTime<Utc>> {
    let dir = backup_dir.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let entries = std::fs::read_dir(&dir).ok()?;
        let mut newest: Option<chrono::DateTime<Utc>> = None;
        for entry in entries.flatten() {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let Some(ts) = parse_local_backup_timestamp(&name) else {
                continue;
            };
            if entry.file_type().ok().is_some_and(|ft| ft.is_file()) {
                newest = Some(newest.map_or(ts, |prev| prev.max(ts)));
            }
        }
        newest
    })
    .await
    .ok()
    .flatten()
}

/// Rotate automatically created local `recall_backup_*.db` snapshots in
/// `backup_dir`, keeping the newest `keep_count.max(1)` snapshots and removing
/// any older snapshots (as well as snapshots older than `retention_days`, while
/// always preserving at least the single newest backup).
///
/// Custom user-named `.db` files are never touched.
pub async fn apply_local_backup_retention(
    backup_dir: &Path,
    keep_count: usize,
    retention_days: Option<u32>,
) -> usize {
    let dir = backup_dir.to_path_buf();
    let keep = keep_count.max(1);
    let now = Utc::now();
    let cutoff = retention_days
        .filter(|&days| days > 0)
        .map(|days| now - chrono::Duration::days(i64::from(days)));

    let candidates = match tokio::task::spawn_blocking(move || {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return Vec::new();
        };
        let mut found: Vec<(chrono::DateTime<Utc>, String)> = entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_str()?.to_owned();
                let ts = parse_local_backup_timestamp(&name)?;
                entry.file_type().ok().filter(|ft| ft.is_file())?;
                Some((ts, name))
            })
            .collect();
        // Newest first.
        found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
        found
    })
    .await
    {
        Ok(list) => list,
        Err(e) => {
            warn!(error = %e, "Local backup retention scan failed");
            return 0;
        }
    };

    let mut removed = 0usize;
    for (idx, (ts, name)) in candidates.into_iter().enumerate() {
        // Always retain at least the newest snapshot.
        if idx == 0 {
            continue;
        }
        let exceeds_count = idx >= keep;
        let exceeds_age = cutoff.is_some_and(|limit| ts < limit);
        if !exceeds_count && !exceeds_age {
            continue;
        }
        let path = backup_dir.join(&name);
        match tokio::fs::remove_file(&path).await {
            Ok(()) => {
                removed += 1;
                info!(
                    path = %path.display(),
                    keep_count = keep,
                    "Removed expired local backup snapshot"
                );
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                warn!(
                    path = %path.display(),
                    error = %e,
                    "Failed to remove expired local backup snapshot"
                );
            }
        }
    }
    removed
}

/// Reclaim stale post-restore (`<db>.pre_restore`) and corruption quarantine
/// (`<stem>.corrupted-*.bak` plus `-wal`/`-shm` sidecars) copies once their
/// grace period has elapsed after healthy launches.
pub async fn sweep_stale_recovery_db_copies(
    db_path: &Path,
    pre_restore_max_age: Duration,
    corrupted_max_age: Duration,
) -> usize {
    let Some(parent) = db_path.parent().map(Path::to_path_buf) else {
        return 0;
    };
    let pre_restore_name = db_path
        .with_extension("db.pre_restore")
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "lattice.db.pre_restore".to_string());
    let corrupted_prefix = format!(
        "{}.corrupted-",
        db_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("lattice")
    );

    let now = SystemTime::now();
    let targets = match tokio::task::spawn_blocking(move || {
        let Ok(entries) = std::fs::read_dir(&parent) else {
            return Vec::new();
        };
        let mut stale = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let max_age = if name == pre_restore_name {
                pre_restore_max_age
            } else if name.starts_with(&corrupted_prefix)
                && (name.ends_with(".bak")
                    || name.ends_with(".bak-wal")
                    || name.ends_with(".bak-shm"))
            {
                corrupted_max_age
            } else {
                continue;
            };
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let Ok(modified) = meta.modified() else {
                continue;
            };
            let age = now.duration_since(modified).unwrap_or_default();
            if age >= max_age {
                stale.push(path);
            }
        }
        stale
    })
    .await
    {
        Ok(targets) => targets,
        Err(e) => {
            warn!(error = %e, "Recovery database copy sweep failed");
            return 0;
        }
    };

    let mut removed = 0usize;
    for path in targets {
        match tokio::fs::remove_file(&path).await {
            Ok(()) => {
                removed += 1;
                info!(path = %path.display(), "Removed stale recovery database copy");
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                warn!(
                    path = %path.display(),
                    error = %e,
                    "Failed to remove stale recovery database copy"
                );
            }
        }
    }
    removed
}

/// Best-effort cleanup for a sibling snapshot after success or failure.
struct TemporarySnapshot(PathBuf);

impl Drop for TemporarySnapshot {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Validate that a backup file name is one plain name.
///
/// The name is the last component of the caller's path and is never URL-decoded,
/// so a literal `%2e%2e` is just characters on disk.
fn validate_safe_filename(filename: &str) -> Result<()> {
    single_file_name(filename).map_err(|reason| match reason {
        PathUnsafe::ParentDir => {
            AppError::Security("Filename contains directory traversal (..)".to_string())
        }
        PathUnsafe::NulByte => AppError::Security("Filename contains null byte".to_string()),
        PathUnsafe::NotSingleName | PathUnsafe::NotRepoId => {
            AppError::Security("Filename cannot be a path".to_string())
        }
    })
}

pub(crate) async fn remove_db_wal_sidecars(db_path: &Path) -> std::io::Result<()> {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    for suffix in ["-wal", "-shm"] {
        let mut raw = db_path.as_os_str().to_os_string();
        raw.push(suffix);
        let sidecar = PathBuf::from(raw);
        let mut delay = std::time::Duration::from_millis(20);
        loop {
            match tokio::fs::remove_file(&sidecar).await {
                Ok(()) => break,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
                Err(error)
                    if cfg!(windows)
                        && matches!(error.raw_os_error(), Some(32 | 33))
                        && tokio::time::Instant::now() < deadline =>
                {
                    tokio::time::sleep_until((tokio::time::Instant::now() + delay).min(deadline))
                        .await;
                    delay = (delay * 2).min(std::time::Duration::from_millis(250));
                }
                Err(error) => {
                    error!(
                        path = %sidecar.display(),
                        %error,
                        "failed to remove stale database sidecar"
                    );
                    return Err(error);
                }
            }
        }
    }
    Ok(())
}

/// Rename a SQLite database file right after `database.close().await`.
///
/// SQLx closes its underlying SQLite file handles asynchronously on worker
/// threads; on Windows `rename` can transiently fail with sharing/lock
/// violations (`ERROR_SHARING_VIOLATION` 32 / `ERROR_LOCK_VIOLATION` 33) until
/// those handles close.
pub(crate) async fn rename_db_after_close(from: &Path, to: &Path) -> std::io::Result<()> {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut delay = std::time::Duration::from_millis(20);
    loop {
        match tokio::fs::rename(from, to).await {
            Err(error)
                if cfg!(windows)
                    && matches!(error.raw_os_error(), Some(32 | 33))
                    && tokio::time::Instant::now() < deadline =>
            {
                tokio::time::sleep_until((tokio::time::Instant::now() + delay).min(deadline)).await;
                delay = (delay * 2).min(std::time::Duration::from_millis(250));
            }
            result => return result,
        }
    }
}

/// Put the pre-restore safety copy back as the live database. Returns what to
/// tell the user when that fails, including the path to inspect for recovery.
pub(crate) async fn roll_back_database(safety: &Path, db_path: &Path) -> Option<String> {
    if let Err(e) = remove_db_wal_sidecars(db_path).await {
        error!(
            safety_copy = %safety.display(),
            error = %e,
            "Could not clear stale database journal files during rollback"
        );
        return Some(format!(
            " Could not clear stale database journal files ({e}). Check the safety copy at {} before retrying.",
            safety.display()
        ));
    }
    // repository-barrier-allow: rolling back the live database file.
    match rename_db_after_close(safety, db_path).await {
        Ok(()) => {
            info!("Rolled back to original database");
            None
        }
        Err(e) => {
            error!(
                safety_copy = %safety.display(),
                error = %e,
                "Could not roll back to the original database"
            );
            Some(format!(
                " Your original database could not be put back automatically. Check the safety copy at {} before retrying.",
                safety.display()
            ))
        }
    }
}

/// Backup adapter using SQLite backup API.
pub struct BackupAdapter {
    database: Database,
    db_path: PathBuf,
}

impl BackupAdapter {
    /// `VACUUM INTO` the live database at `destination`, replacing an older
    /// safety copy. `VACUUM INTO` refuses an existing file, and a stale copy
    /// from an earlier restore is worth less than a current one.
    async fn write_safety_copy(&self, destination: &Path) -> Result<()> {
        // Build and verify the new copy before touching the last recovery
        // point. A failed VACUUM (disk full, locked/corrupt DB, etc.) must not
        // destroy the previous safety copy.
        let file_name = destination
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("database.db");
        let temp_path =
            destination.with_file_name(format!(".{file_name}.{}.tmp", uuid::Uuid::new_v4()));
        let _temporary_snapshot = TemporarySnapshot(temp_path.clone());
        let temp_str = temp_path.to_string_lossy().to_string();
        if let Err(error) = self.database.vacuum_into(&temp_str).await {
            error!("Failed to create safety backup: {}", error);
            return Err(AppError::Database(format!(
                "Failed to create safety backup: {error}"
            )));
        }
        self.validate_backup(&temp_path).await?;

        // The temporary lives beside the destination, so replacement is one
        // same-filesystem rename. If it fails, the original recovery copy is
        // still at its canonical path.
        tokio::fs::rename(&temp_path, destination)
            .await
            .map_err(|error| {
                AppError::FileSystem(format!("Failed to install the new safety backup: {error}"))
            })?;
        Ok(())
    }

    pub fn new(database: Database, db_path: PathBuf) -> Self {
        Self { database, db_path }
    }

    /// Generate timestamped backup filename
    fn generate_backup_filename(&self) -> String {
        let timestamp = Utc::now().format("%Y%m%d_%H%M%S");
        format!("recall_backup_{}.db", timestamp)
    }

    /// Get metadata about a backup file
    async fn get_backup_info(&self, path: &PathBuf) -> Result<BackupInfoData> {
        let metadata = tokio::fs::metadata(path)
            .await
            .map_err(|e| AppError::FileSystem(format!("Failed to read backup metadata: {}", e)))?;

        let created_at = metadata
            .created()
            .or_else(|_| metadata.modified())
            .map(|time| {
                let datetime: chrono::DateTime<Utc> = time.into();
                datetime.to_rfc3339()
            })
            .unwrap_or_else(|_| Utc::now().to_rfc3339());

        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown")
            .to_string();

        // Try to open backup file and get file count
        let file_count = self.get_backup_file_count(path).await.unwrap_or(0);

        let version = self
            .get_backup_version(path)
            .await
            .unwrap_or_else(|| APP_VERSION.to_string());

        Ok(BackupInfoData {
            path: path.to_string_lossy().to_string(),
            name,
            created_at,
            version,
            file_count,
            size: metadata.len(),
        })
    }

    /// Get file count from backup database
    async fn get_backup_file_count(&self, path: &Path) -> Option<usize> {
        // Open backup database read-only
        let database = open_to_read(path).await.ok()?;

        let count = database_repository::database_document_count(&database).await;

        database.close().await;

        Some(count.ok()? as usize)
    }

    /// Get version from backup metadata
    async fn get_backup_version(&self, path: &Path) -> Option<String> {
        let database = match open_to_read(path).await {
            Ok(database) => database,
            Err(error) => {
                warn!(
                    "Failed to open backup database for version lookup ({}): {}",
                    path.display(),
                    error
                );
                return None;
            }
        };

        let lookup = database_repository::backup_schema_version(&database).await;
        database.close().await;

        let version = match lookup {
            Ok(database_repository::SchemaVersion::NoTable) => return None,
            Ok(database_repository::SchemaVersion::Table(version)) => version,
            Err(database_repository::SchemaVersionError::Check(error)) => {
                warn!(
                    "Failed to check schema_version table in backup ({}): {}",
                    path.display(),
                    error
                );
                return None;
            }
            Err(database_repository::SchemaVersionError::Read(error)) => {
                warn!(
                    "Failed to read backup schema version ({}): {}",
                    path.display(),
                    error
                );
                return None;
            }
        };

        if version.is_none() {
            warn!(
                "schema_version table is empty in backup ({}).",
                path.display()
            );
        }

        version.map(|value| value.to_string())
    }

    /// Validate backup file integrity
    async fn validate_backup(&self, path: &Path) -> Result<()> {
        if !path.exists() {
            return Err(AppError::NotFound(format!(
                "Backup file not found: {}",
                path.display()
            )));
        }

        // Try to open the backup database
        let database = open_to_read(path)
            .await
            .map_err(|e| AppError::Database(format!("Invalid backup file: {}", e)))?;

        let checked = database_repository::database_integrity_check(&database).await;

        database.close().await;

        let result = checked
            .map_err(|e| AppError::Database(format!("Backup integrity check failed: {}", e)))?;

        if result != "ok" {
            return Err(AppError::Database(format!(
                "Backup integrity check failed: {}",
                result
            )));
        }

        Ok(())
    }
}

#[async_trait]
impl BackupPort for BackupAdapter {
    async fn create_backup(&self, path: Option<PathBuf>) -> Result<String, AppError> {
        // SECURITY FIX (CWE-22): Establish allowed backup root directory
        let backup_root = self
            .db_path
            .parent()
            .ok_or_else(|| AppError::FileSystem("Invalid database path".to_string()))?
            .join("backups");

        tokio::fs::create_dir_all(&backup_root).await.map_err(|e| {
            AppError::FileSystem(format!("Failed to create backup directory: {}", e))
        })?;

        // Canonicalize the backup root to get absolute path
        let canonical_backup_root = backup_root.canonicalize().map_err(|e| {
            AppError::FileSystem(format!("Failed to canonicalize backup directory: {}", e))
        })?;

        // Determine and validate the backup path
        let backup_path = match path {
            Some(p) => {
                // SECURITY: Validate user-provided path to prevent directory traversal
                // and ensure it is under the backup root
                let canonical_path = if p.exists() {
                    p.canonicalize().map_err(|e| {
                        error!("Failed to canonicalize backup path: {}", e);
                        AppError::InvalidInput(format!("Invalid backup path: {}", e))
                    })?
                } else {
                    // For non-existent paths, canonicalize parent and append filename
                    let parent = p
                        .parent()
                        .ok_or_else(|| AppError::InvalidInput("Invalid backup path".to_string()))?;
                    let filename = p.file_name().ok_or_else(|| {
                        AppError::InvalidInput("Invalid backup filename".to_string())
                    })?;

                    // SECURITY: Validate filename for directory traversal patterns
                    let filename_str = filename.to_str().ok_or_else(|| {
                        AppError::InvalidInput("Invalid filename encoding".to_string())
                    })?;
                    validate_safe_filename(filename_str)?;

                    parent
                        .canonicalize()
                        .map_err(|e| {
                            error!("Failed to canonicalize backup parent: {}", e);
                            AppError::InvalidInput(format!("Invalid backup path: {}", e))
                        })?
                        .join(filename)
                };

                // Confinement to the backup root is deliberate and load-bearing:
                // `plugin_create_backup` is a webview-callable Tauri command, so
                // without this a hostile frontend could write a file anywhere the
                // user can write. Do not relax this to "honour the user's chosen
                // path" without first splitting trusted (scheduler, reading
                // validated settings) from untrusted (IPC) callers — see SET-4.
                // The corresponding half of SET-4 is fixed in settings
                // validation, which now rejects an out-of-root `backupPath` at
                // save time so the user sees an error immediately, instead of
                // every scheduled backup failing silently forever.
                if !canonical_path.starts_with(&canonical_backup_root) {
                    error!(
                        "Backup path outside allowed directory: {}",
                        canonical_path.display()
                    );
                    return Err(AppError::PermissionDenied(format!(
                        "Backup path outside allowed directory: {}",
                        canonical_path.display()
                    )));
                }

                // If validated path is a directory, append generated filename
                if canonical_path.is_dir() {
                    canonical_path.join(self.generate_backup_filename())
                } else {
                    canonical_path
                }
            }
            None => canonical_backup_root.join(self.generate_backup_filename()),
        };

        info!("Creating backup at: {}", backup_path.display());

        let backup_path_str = backup_path.to_string_lossy().to_string();

        self.database
            .vacuum_into(&backup_path_str)
            .await
            .map_err(|e| {
                error!("Backup failed: {}", e);
                AppError::Database(format!("Failed to create backup: {}", e))
            })?;

        if !backup_path.exists() {
            return Err(AppError::FileSystem(
                "Backup file was not created".to_string(),
            ));
        }

        info!("Backup created successfully: {}", backup_path.display());

        Ok(backup_path.to_string_lossy().to_string())
    }

    async fn restore_backup(&self, path: PathBuf) -> Result<(), AppError> {
        info!("Starting backup restore from: {}", path.display());

        // 1. Validate backup before restore
        self.validate_backup(&path).await?;

        // 2. Create safety backup of current database. Through the open database,
        // not a file copy: the database runs in WAL mode, and a copy of the
        // main file alone leaves out every committed transaction not yet
        // checkpointed — the most recent chats and imports.
        let current_backup = self.db_path.with_extension("db.pre_restore");
        if self.db_path.exists() {
            self.write_safety_copy(&current_backup).await?;
            info!("Created safety backup at: {}", current_backup.display());
        }

        // 3. Close all database connections
        info!("Closing database connections...");
        self.database.close().await;

        // 4. Replace database file atomically
        // Use temp file + rename for atomicity
        let temp_path = self.db_path.with_extension("db.restoring");

        let copied = match tokio::fs::copy(&path, &temp_path).await {
            Ok(_) => crate::infrastructure::storage::file_intents::forget_all_in(&temp_path)
                .await
                .map_err(|e| {
                    std::io::Error::other(format!(
                        "could not clear the restored database's file records: {e}"
                    ))
                }),
            Err(e) => Err(e),
        };
        match copied {
            Ok(()) => {
                let swapped = match remove_db_wal_sidecars(&self.db_path).await {
                    Ok(()) => rename_db_after_close(&temp_path, &self.db_path).await,
                    Err(e) => Err(e),
                };
                // Atomic rename
                match swapped {
                    Ok(_) => {
                        info!("Database restored successfully");
                        info!("Old database backed up to: {}", current_backup.display());
                        warn!("Application restart required to reconnect to restored database");
                        Ok(())
                    }
                    Err(e) => {
                        // Rollback: restore from safety backup
                        error!("Failed to rename restored database: {}", e);
                        let mut note = String::new();
                        if current_backup.exists() {
                            note = roll_back_database(&current_backup, &self.db_path)
                                .await
                                .unwrap_or_default();
                        }
                        let _ = tokio::fs::remove_file(&temp_path).await;
                        Err(AppError::FileSystem(format!(
                            "Failed to restore database: {}.{}",
                            e, note
                        )))
                    }
                }
            }
            Err(e) => {
                error!("Failed to copy backup file: {}", e);
                let _ = tokio::fs::remove_file(&temp_path).await;
                // Rollback: restore from safety backup if needed
                let mut note = String::new();
                if current_backup.exists() && !self.db_path.exists() {
                    note = roll_back_database(&current_backup, &self.db_path)
                        .await
                        .unwrap_or_default();
                }
                Err(AppError::FileSystem(format!(
                    "Failed to copy backup: {}.{}",
                    e, note
                )))
            }
        }
    }

    async fn list_backups(&self, data_dir: PathBuf) -> Result<Vec<BackupInfoData>, AppError> {
        let backup_dir = data_dir.join("backups");

        if !backup_dir.exists() {
            return Ok(Vec::new());
        }

        let mut entries = tokio::fs::read_dir(&backup_dir)
            .await
            .map_err(|e| AppError::FileSystem(format!("Failed to read backup directory: {}", e)))?;

        let mut backups = Vec::new();

        while let Some(entry) = entries
            .next_entry()
            .await
            .map_err(|e| AppError::FileSystem(format!("Failed to read directory entry: {}", e)))?
        {
            let path = entry.path();

            // Only include .db files
            if path.extension().and_then(|s| s.to_str()) == Some("db") {
                if let Ok(info) = self.get_backup_info(&path).await {
                    backups.push(info);
                }
            }
        }

        backups.sort_by(|a, b| b.created_at.cmp(&a.created_at));

        Ok(backups)
    }
}

#[cfg(test)]
#[path = "adapter_tests.rs"]
mod tests;
