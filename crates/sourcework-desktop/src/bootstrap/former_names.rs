//! The one-time move of a library made while the app was called Lattice.
//!
//! The database is renamed last, so as long as `lattice.db` is there the move
//! is not finished. Every step before it can run again: a folder already moved
//! is left alone, and a path already updated no longer matches.

use std::io;
use std::path::{Path, PathBuf};

use crate::infrastructure::persistence::database::connection::{move_database, reports_corruption};
use serde_json::Value;
use sourcework_core::shared::error::{AppError, Result, ResultExt};
use sourcework_core::shared::fs::roots::{
    self,
    former::{self, FolderMove},
};
use sourcework_core::shared::persistence::open_to_change;
use sourcework_store::moved_folders::{names_a_vault, update_paths_in, update_paths_in_json};
use tokio::io::AsyncWriteExt;

const FORMER_DATABASE_FILE: &str = "lattice.db";
const FORMER_LOCK_FILE: &str = ".lattice.lock";
const LOCK_FILE: &str = ".sourcework.lock";
/// In a data directory whose own path changed, until the paths saved in the
/// library say so too.
const RELOCATED_MARKER: &str = ".sourcework-relocated";
/// Present inside a former folder while entries are being merged into a
/// pre-existing destination folder, so an interrupted merge always resumes.
const MERGING_MARKER: &str = ".sourcework-merging";
/// The database as it was before the move, kept for the user.
const SAFETY_COPY: &str = "before-sourcework-names.db";

/// How the names of files in the data directory start that now start otherwise:
/// the id a Hub knows this library by, the tokens for the Hubs it knows, and
/// databases set aside by a restore or a repair.
const RENAMED_FILES: [(&str, &str); 4] = [
    (".lattice-instance-id", ".sourcework-instance-id"),
    (".lattice-hub-spoke.", ".sourcework-hub-spoke."),
    ("lattice.db.", "sourcework.db."),
    ("lattice.corrupted-", "sourcework.corrupted-"),
];
/// Where a vault has its notes.
const NOTES_FOLDER: &str = "notes";
/// Files nothing reads any more.
const DROPPED_FILES: [&str; 2] = [FORMER_LOCK_FILE, ".lattice.lock.pid"];

/// What the user reads when the move stops half way.
const UNFINISHED: &str =
    "Sourcework could not finish renaming the library from its time as Lattice. \
     Nothing was deleted; start Sourcework again to carry on where it stopped";

/// Renames the folders the system names after the app's id. The desktop app
/// calls this before it has a window, because the web view makes its storage
/// folder anew as soon as one opens.
pub fn move_id_folders() -> Result<()> {
    move_id_folders_in(&former::id_folders()).context(UNFINISHED)
}

fn move_id_folders_in(folders: &[FolderMove]) -> Result<()> {
    // Check every folder's lock upfront before moving any sibling folder
    // (such as WebKit or Caches), so a running Lattice or Sourcework instance
    // never loses its WebView or cache directory while running.
    for folder in folders {
        if exists(&folder.from)? {
            refuse_while_in_use(&folder.from)?;
        }
    }
    folders.iter().try_for_each(move_id_folder)
}

fn move_id_folder(folder: &FolderMove) -> Result<()> {
    if !exists(&folder.from)? {
        return Ok(());
    }
    refuse_while_in_use(&folder.from)?;
    let library = has_library(&folder.from)?;
    let merging_marker = folder.from.join(MERGING_MARKER);
    let resuming = exists(&merging_marker)?;
    if exists(&folder.to)? {
        if !resuming {
            let skip = if library {
                has_library(&folder.to)?
            } else {
                !is_dir_empty(&folder.to)?
            };
            if skip {
                // Someone went back to Lattice after the move, or `folder.to`
                // already holds live data. Leave what is here in use.
                return Ok(());
            }
        }
        if library {
            let marker = folder.from.join(RELOCATED_MARKER);
            std::fs::write(&marker, "").map_err(|error| failed(&marker, &error))?;
        }
        std::fs::write(&merging_marker, "").map_err(|error| failed(&merging_marker, &error))?;
        match merge_id_folder(&folder.from, &folder.to) {
            Err(error)
                if error.kind() == io::ErrorKind::NotFound
                    && !exists(&folder.from)?
                    && exists(&folder.to)? =>
            {
                return Ok(());
            }
            renamed => renamed.map_err(|error| failed(&folder.from, &error))?,
        }
        let _ = std::fs::remove_file(&merging_marker);
        match std::fs::remove_dir(&folder.from) {
            Err(error) if error.kind() != io::ErrorKind::DirectoryNotEmpty => {
                return Err(failed(&folder.from, &error));
            }
            _ => {}
        }
        return Ok(());
    }
    if library {
        let marker = folder.from.join(RELOCATED_MARKER);
        std::fs::write(&marker, "").map_err(|error| failed(&marker, &error))?;
    }
    if let Some(parent) = folder.to.parent() {
        std::fs::create_dir_all(parent).map_err(|error| failed(parent, &error))?;
    }
    match std::fs::rename(&folder.from, &folder.to) {
        // Another process of ours moved the entire folder first.
        Err(error)
            if error.kind() == io::ErrorKind::NotFound
                && !exists(&folder.from)?
                && exists(&folder.to)? =>
        {
            Ok(())
        }
        renamed => renamed.map_err(|error| failed(&folder.from, &error)),
    }
}

/// Merges `from` into an existing `to`, moving non-database files first,
/// SQLite WAL/SHM/journal sidecars next, and the main database file last so an
/// interruption never opens a database without its WAL or relocation marker.
fn merge_id_folder(from: &Path, to: &Path) -> io::Result<()> {
    let mut regular = Vec::new();
    let mut sidecars = Vec::new();
    let mut databases = Vec::new();
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            regular.push(entry.path());
            continue;
        };
        if name_str == MERGING_MARKER {
            continue;
        }
        if name_str == FORMER_DATABASE_FILE || name_str == "sourcework.db" {
            databases.push(entry.path());
        } else if name_str.starts_with("lattice.db-") || name_str.starts_with("sourcework.db-") {
            sidecars.push(entry.path());
        } else {
            regular.push(entry.path());
        }
    }
    for path in regular.into_iter().chain(sidecars).chain(databases) {
        if let Some(name) = path.file_name() {
            merge_into(&path, &to.join(name))?;
        }
    }
    Ok(())
}

fn is_dir_empty(dir: &Path) -> Result<bool> {
    let mut entries = std::fs::read_dir(dir).map_err(|error| failed(dir, &error))?;
    Ok(entries.next().is_none())
}

fn has_library(data_dir: &Path) -> Result<bool> {
    Ok(exists(&data_dir.join(FORMER_DATABASE_FILE))? || exists(&roots::database_file(data_dir))?)
}

/// The locks are let go again before the folder moves: Windows renames no
/// folder with an open file in it.
fn refuse_while_in_use(data_dir: &Path) -> Result<()> {
    for name in [FORMER_LOCK_FILE, LOCK_FILE] {
        let path = data_dir.join(name);
        if exists(&path)? {
            lock(&path)?;
        }
    }
    Ok(())
}

/// Gives the library in `data_dir` its current names, if it still has the old
/// ones, and returns its database. The caller holds the instance lock.
pub async fn settle(data_dir: &Path) -> Result<PathBuf> {
    settle_with(
        data_dir,
        former::app_folders(),
        former::id_folders(),
        former::default_vault(),
    )
    .await
    .context(UNFINISHED)
}

async fn settle_with(
    data_dir: &Path,
    app_folders: Vec<FolderMove>,
    id_folders: Vec<FolderMove>,
    vault: Option<FolderMove>,
) -> Result<PathBuf> {
    let database = roots::database_file(data_dir);
    let former_database = data_dir.join(FORMER_DATABASE_FILE);
    let marker = data_dir.join(RELOCATED_MARKER);
    let relocated = if exists(&marker)? {
        id_folders
    } else {
        Vec::new()
    };
    if exists(&former_database)? && !exists(&database)? {
        move_library(
            data_dir,
            &former_database,
            &database,
            app_folders,
            relocated,
            vault,
        )
        .await?;
    } else if !relocated.is_empty() && exists(&database)? {
        keep_safety_copy(data_dir, &database).await?;
        let settings_file = data_dir.join("settings.json");
        if let Some(mut settings) = read_settings(&settings_file).await? {
            update_paths_in_json(&mut settings, &relocated);
            write_settings(&settings_file, &settings).await?;
        }
        update_library_paths(&database, &relocated).await?;
    }
    match std::fs::remove_file(&marker) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(failed(&marker, &error)),
        _ => Ok(database),
    }
}

async fn move_library(
    data_dir: &Path,
    former_database: &Path,
    database: &Path,
    app_folders: Vec<FolderMove>,
    relocated: Vec<FolderMove>,
    vault: Option<FolderMove>,
) -> Result<()> {
    tracing::info!(data_dir = %data_dir.display(), "Renaming a library made as Lattice");
    // Held until the end, so a copy of the old app cannot open what is moving.
    let _former_app = keep_former_app_out(data_dir)?;
    keep_safety_copy(data_dir, former_database).await?;

    let mut moved = relocated;
    for folder in app_folders {
        if exists(&folder.from)? {
            merge_into(&folder.from, &folder.to).map_err(|error| failed(&folder.from, &error))?;
        }
        if exists(&folder.to)? {
            moved.push(folder);
        }
    }
    let settings_file = data_dir.join("settings.json");
    let mut settings = read_settings(&settings_file).await?;
    if let Some(folder) = vault {
        moved.extend(move_vault(folder, settings.as_mut())?);
    }
    if let Some(settings) = settings.as_mut() {
        update_paths_in_json(settings, &moved);
        write_settings(&settings_file, settings).await?;
    }
    moved.extend(rename_files(data_dir).map_err(|error| failed(data_dir, &error))?);
    let paths = update_library_paths(former_database, &moved).await?;

    move_database(former_database, database)
        .await
        .map_err(|error| failed(former_database, &error))?;
    for name in DROPPED_FILES {
        if let Err(error) = std::fs::remove_file(data_dir.join(name)) {
            if error.kind() != io::ErrorKind::NotFound {
                tracing::warn!(%error, name, "Could not remove a file only Lattice used");
            }
        }
    }
    tracing::info!(
        folders = moved.len(),
        paths,
        "The library has its new names"
    );
    Ok(())
}

async fn update_library_paths(database: &Path, moved: &[FolderMove]) -> Result<u64> {
    match update_paths_in(database, moved).await {
        Err(error) if reports_corruption(&error.to_string()) => {
            // Opening the library recovers what can be recovered, under
            // either name; failing here would lock the user out of it.
            tracing::error!(%error, "Paths in a damaged database were not updated");
            Ok(0)
        }
        updated => updated,
    }
}

fn keep_former_app_out(data_dir: &Path) -> Result<std::fs::File> {
    lock(&data_dir.join(FORMER_LOCK_FILE))
}

fn lock(path: &Path) -> Result<std::fs::File> {
    let file = std::fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(path)
        .map_err(|error| failed(path, &error))?;
    let message = if path.file_name().and_then(|n| n.to_str()) == Some(LOCK_FILE) {
        "Sourcework is already running. Quit it, then start Sourcework again"
    } else {
        "Lattice is still running. Quit it, then start Sourcework"
    };
    file.try_lock()
        .map_err(|_| AppError::InvalidState(message.into()))?;
    Ok(file)
}

/// Copies the database once: a later attempt must not replace the copy with a
/// half-moved one.
async fn keep_safety_copy(data_dir: &Path, database: &Path) -> Result<()> {
    // Opening it this way writes the `-wal` file back into the database, so
    // that one file is all of it, for the copy and for the rename.
    match open_to_change(database).await {
        Ok(database) => database.close().await,
        Err(error) if reports_corruption(&error.to_string()) => {}
        Err(error) => return Err(error.into()),
    }
    let copies = data_dir.join("backups");
    let copy = copies.join(SAFETY_COPY);
    if exists(&copy)? {
        return Ok(());
    }
    let partial = copies.join(format!("{SAFETY_COPY}.part"));
    let copied = async {
        tokio::fs::create_dir_all(&copies).await?;
        tokio::fs::copy(database, &partial).await?;
        tokio::fs::rename(&partial, &copy).await
    };
    copied.await.map_err(|error| failed(&copy, &error))
}

/// Renames what [`RENAMED_FILES`] lists. Returns also what an earlier attempt
/// renamed, whose paths may not have been updated.
fn rename_files(data_dir: &Path) -> io::Result<Vec<FolderMove>> {
    let mut renamed = Vec::new();
    for entry in std::fs::read_dir(data_dir)? {
        let name = entry?.file_name();
        let Some(name) = name.to_str() else { continue };
        for (former, current) in RENAMED_FILES {
            let Some(rest) = name
                .strip_prefix(former)
                .or_else(|| name.strip_prefix(current))
            else {
                continue;
            };
            let from = data_dir.join(format!("{former}{rest}"));
            let to = data_dir.join(format!("{current}{rest}"));
            if name.starts_with(former) {
                std::fs::rename(&from, &to)?;
            }
            renamed.push(FolderMove { from, to });
        }
    }
    Ok(renamed)
}

/// Moves the notes folder, unless the user chose where it is. If the new name
/// is taken by some other folder, theirs stays and the notes keep their place,
/// which the settings then name.
fn move_vault(folder: FolderMove, settings: Option<&mut Value>) -> Result<Option<FolderMove>> {
    if settings.as_deref().is_some_and(names_a_vault) {
        return Ok(None);
    }
    if !exists(&folder.from)? {
        // Never made, or moved by an attempt that stopped later.
        return Ok(exists(&folder.to)?.then_some(folder));
    }
    if !exists(&folder.from.join(NOTES_FOLDER))? {
        // Something else of the user's with that name, such as a copy of the
        // app's source code.
        return Ok(None);
    }
    if !exists(&folder.to)? {
        std::fs::rename(&folder.from, &folder.to).map_err(|error| failed(&folder.from, &error))?;
        return Ok(Some(folder));
    }
    if let (Some(vault), Some(path)) = (
        settings.and_then(|settings| settings.pointer_mut("/settings/vault")),
        folder.from.to_str(),
    ) {
        if let Some(vault) = vault.as_object_mut() {
            vault.insert("vaultPath".into(), path.into());
        }
    }
    Ok(None)
}

/// Moves `from` to `to`. Where both exist, what `to` lacks moves in and the
/// rest stays put.
fn merge_into(from: &Path, to: &Path) -> io::Result<()> {
    if std::fs::symlink_metadata(to).is_err() {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        return std::fs::rename(from, to);
    }
    if !(std::fs::symlink_metadata(from)?.is_dir() && to.is_dir()) {
        return Ok(());
    }
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        merge_into(&entry.path(), &to.join(entry.file_name()))?;
    }
    match std::fs::remove_dir(from) {
        Err(error) if error.kind() != io::ErrorKind::DirectoryNotEmpty => Err(error),
        _ => Ok(()),
    }
}

async fn read_settings(path: &Path) -> Result<Option<Value>> {
    let text = match tokio::fs::read_to_string(path).await {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(failed(path, &error)),
    };
    // The settings repository reports a damaged file and says what to do.
    Ok(serde_json::from_str(&text).ok())
}

async fn write_settings(path: &Path, settings: &Value) -> Result<()> {
    let text = serde_json::to_string_pretty(settings)
        .map_err(|error| AppError::InternalError(format!("Could not write settings: {error}")))?;
    let new = path.with_extension("json.renaming");
    let written = async {
        // Older files can hold a key in plain text, so only the owner reads it.
        let mut options = tokio::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        options.mode(0o600);
        let mut file = options.open(&new).await?;
        file.write_all(text.as_bytes()).await?;
        file.sync_all().await?;
        drop(file);
        tokio::fs::rename(&new, path).await
    };
    written.await.map_err(|error| failed(path, &error))
}

fn exists(path: &Path) -> Result<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(failed(path, &error)),
    }
}

fn failed(path: &Path, error: &io::Error) -> AppError {
    AppError::FileSystem(format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests;
