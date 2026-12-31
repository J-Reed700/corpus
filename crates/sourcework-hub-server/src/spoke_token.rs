//! The spoke's Hub token on disk: one owner-only file per saved connection.
//!
//! Every save writes a new file outside the database transaction, so one that
//! fails part-way leaves the working connection's token alone. Once a save or
//! disconnect commits, it discards only the file it replaced, so two saves at
//! once cannot remove each other's token and SQLite's write lock is never held
//! while a file is written. A crash in between leaves a file nothing names;
//! [`clean_up`] removes those at the next start, before anything can save.

use super::repository::spoke_store;
use sourcework_core::shared::error::{AppError, Result};
use sourcework_core::shared::persistence::Database;
use std::io::Write;
use std::path::{Path, PathBuf};
use uuid::Uuid;

const PREFIX: &str = ".sourcework-hub-spoke.";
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

/// Removes the token files in `data_dir` that the saved settings do not name.
///
/// Only for the start of the app or of a headless Hub: later on, a save may have
/// written a file that the settings do not name yet.
pub async fn clean_up(db: &Database, data_dir: &Path) -> Result<()> {
    let settings = spoke_store::load_spoke_settings(db).await?;
    let dir = data_dir.to_path_buf();
    tokio::task::spawn_blocking(move || remove_unused(&dir, settings.credential_ref.as_deref()))
        .await
        .map_err(|error| AppError::InternalError(format!("Token file cleanup failed: {error}")))
}

/// Removes every token file in `data_dir` except the one `keep` names.
///
/// Only the file name is compared: it is unique, while the folder may be spelled
/// differently from when the token was saved.
fn remove_unused(data_dir: &Path, keep: Option<&str>) {
    let keep = keep.and_then(|path| Path::new(path).file_name());
    let entries = match std::fs::read_dir(data_dir) {
        Ok(entries) => entries,
        Err(error) => {
            tracing::warn!(%error, "Could not look for unused Hub token files");
            return;
        }
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let is_token = name
            .to_str()
            .is_some_and(|name| name.starts_with(PREFIX) && name.ends_with(SUFFIX));
        if is_token && keep != Some(name.as_os_str()) {
            discard(&entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_token_files_that_nothing_names_are_removed() {
        let dir = tempfile::tempdir().unwrap();
        let kept = write_new(dir.path(), "current").unwrap();
        let left_over = write_new(dir.path(), "from a save that crashed").unwrap();
        let unrelated = dir.path().join("sourcework.db");
        std::fs::write(&unrelated, "data").unwrap();

        // The settings may spell the folder differently from how it is opened now.
        let named = Path::new("elsewhere").join(kept.file_name().unwrap());
        remove_unused(dir.path(), named.to_str());
        assert!(kept.exists() && unrelated.exists() && !left_over.exists());

        remove_unused(dir.path(), None);
        assert!(!kept.exists() && unrelated.exists());
    }
}
