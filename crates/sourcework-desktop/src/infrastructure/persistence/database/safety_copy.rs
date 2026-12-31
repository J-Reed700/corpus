//! The copy kept of a library from before its first update.

use std::path::{Path, PathBuf};

use sourcework_core::shared::error::{AppError, Result};
use sourcework_core::shared::fs::held_files::rename_closed_file;

use super::open_to_change;

/// Beside the database, where the app's local backups are.
const FOLDER: &str = "backups";
const BEFORE_FIRST_UPDATE: &str = "before-first-update.db";
/// The copy the move from Lattice's file names makes. It holds the same
/// library, so there is no need for two.
const BEFORE_RENAMING: &str = "before-sourcework-names.db";

/// Copies the closed database at `db_path`, unless a copy is there already.
pub async fn keep_before_first_update(db_path: &Path) -> Result<()> {
    let folder = folder_of(db_path);
    for name in [BEFORE_FIRST_UPDATE, BEFORE_RENAMING] {
        if exists(&folder.join(name)).await? {
            return Ok(());
        }
    }
    into_one_file(db_path).await?;
    let copy = folder.join(BEFORE_FIRST_UPDATE);
    copy_file(db_path, &copy).await?;
    tracing::info!(copy = %copy.display(), "Kept a copy of the library from before its first update");
    Ok(())
}

/// Keeps the closed database at `db_path`, already in one file, as `name`
/// among the backups, and returns where. The original stays where it is.
pub(super) async fn keep_as(db_path: &Path, name: &str) -> Result<PathBuf> {
    let folder = folder_of(db_path);
    let mut kept = folder.join(name);
    let mut number = 2;
    while exists(&kept).await? {
        let (stem, extension) = name.rsplit_once('.').unwrap_or((name, "db"));
        kept = folder.join(format!("{stem}-{number}.{extension}"));
        number += 1;
    }
    tokio::fs::create_dir_all(&folder)
        .await
        .map_err(|error| failed(&folder, &error))?;
    // A second name for the same file takes no space; not every disk has them.
    if tokio::fs::hard_link(db_path, &kept).await.is_err() {
        copy_file(db_path, &kept).await?;
    }
    Ok(kept)
}

/// Writes the `-wal` file back, so that the one file is all of the library.
pub(super) async fn into_one_file(db_path: &Path) -> Result<()> {
    open_to_change(db_path).await?.close().await;
    Ok(())
}

async fn copy_file(from: &Path, to: &Path) -> Result<()> {
    let partial = to.with_extension("db.part");
    let copied = async {
        if let Some(folder) = to.parent() {
            tokio::fs::create_dir_all(folder).await?;
        }
        tokio::fs::copy(from, &partial).await?;
        rename_closed_file(partial.clone(), to.to_path_buf()).await
    }
    .await;
    if let Err(error) = copied {
        // Half a copy is no use, and a full disk needs the room back.
        let _ = tokio::fs::remove_file(&partial).await;
        return Err(AppError::FileSystem(format!(
            "Could not copy the library to {} before updating it: {error}",
            to.display()
        )));
    }
    Ok(())
}

fn folder_of(db_path: &Path) -> PathBuf {
    db_path.with_file_name(FOLDER)
}

async fn exists(path: &Path) -> Result<bool> {
    tokio::fs::try_exists(path)
        .await
        .map_err(|error| failed(path, &error))
}

fn failed(path: &Path, error: &std::io::Error) -> AppError {
    AppError::FileSystem(format!("{}: {error}", path.display()))
}
