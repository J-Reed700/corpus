//! The spoke's Hub token on disk: one owner-only file per saved connection.
//!
//! Every save writes a new file outside the database transaction, so one that
//! fails part-way leaves the working connection's token alone. Once a save or
//! disconnect commits, only the exact replaced or cleared token file path is
//! discarded — never sweeping the directory — so concurrent saves never race
//! with cleanup and SQLite's write lock is never held across blocking disk I/O.

use lattice_core::shared::error::{AppError, Result};
use std::io::Write;
use std::path::{Path, PathBuf};
use uuid::Uuid;

const PREFIX: &str = ".lattice-hub-spoke.";
const SUFFIX: &str = ".token";

/// Writes `token` to a new file that only the owner can read, and returns where.
pub fn write_new(data_dir: &Path, token: &str) -> Result<PathBuf> {
    let failed = |error: std::io::Error| {
        tracing::error!(%error, "Failed to save Hub spoke token file");
        AppError::InternalError("Couldn't save the Hub token.".into())
    };
    std::fs::create_dir_all(data_dir).map_err(failed)?;
    let path = data_dir.join(format!("{PREFIX}{}{SUFFIX}", Uuid::new_v4().simple()));
    if let Err(error) = write_owner_only(&path, token) {
        discard(&path);
        return Err(failed(error));
    }
    Ok(path)
}

/// Non-blocking wrapper around [`write_new`] for Tokio async callers.
pub async fn write_new_async(data_dir: &Path, token: &str) -> Result<PathBuf> {
    let dir = data_dir.to_path_buf();
    let secret = zeroize::Zeroizing::new(token.to_owned());
    tokio::task::spawn_blocking(move || write_new(&dir, &secret))
        .await
        .map_err(|error| {
            tracing::error!(%error, "Token file write task failed");
            AppError::InternalError("Couldn't save the Hub token.".into())
        })?
}

fn write_owner_only(path: &Path, token: &str) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    writeln!(file, "{token}")?;
    file.sync_all()
}

/// Removes a token file that is not in use.
pub fn discard(path: &Path) {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => tracing::warn!(%error, "Could not remove an unused Hub token file"),
    }
}

/// Non-blocking wrapper around [`discard`] for Tokio async callers.
pub async fn discard_async(path: PathBuf) {
    if let Err(error) = tokio::task::spawn_blocking(move || discard(&path)).await {
        tracing::warn!(%error, "Token file cleanup task failed");
    }
}
