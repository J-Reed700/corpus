//! Where a pack may be read from or written to. The managed folder and the
//! user's chosen file or folder all go through here: names come from course
//! titles, never overwrite another pack unless the OS save dialog asked, and
//! nothing lands inside the app's own data directory.
use super::{invalid, io_error};
use async_trait::async_trait;
use sourcework_core::shared::error::Result;
use std::path::{Path, PathBuf};

pub const PACK_EXTENSION: &str = "sourcework-learning";
/// What course files were called while the app was called Lattice; they still open.
const FORMER_PACK_EXTENSION: &str = "lattice-learning";
const MAX_STEM_BYTES: usize = 80;
/// Physical 1 GiB compressed pack file OOM guard matching `pack::MAX_COMPRESSED_BYTES`.
const MAX_PACK_BYTES: u64 = 1024 * 1024 * 1024;

/// Asks the user where a pack goes. Destinations outside the app's folder
/// come only from here, never from a path the renderer sends, so an export
/// cannot become an arbitrary write.
#[async_trait]
pub trait DestinationPicker: Send + Sync {
    /// The file for one course, offered under `suggested_file_name`. `None`
    /// when the user dismissed the dialog.
    async fn pick_file(&self, suggested_file_name: &str) -> Result<Option<PathBuf>>;
    /// The folder for every course. `None` when the user dismissed it.
    async fn pick_folder(&self) -> Result<Option<PathBuf>>;
}

/// `<title>.sourcework-learning`, safe as a file name on every desktop OS.
pub(crate) fn pack_file_name(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
        .collect();
    // A leading dot would hide the file; only dots would name the folder or
    // its parent.
    let mut stem = cleaned.trim().trim_start_matches('.').trim_start();
    if stem.len() > MAX_STEM_BYTES {
        let mut end = MAX_STEM_BYTES;
        while !stem.is_char_boundary(end) {
            end -= 1;
        }
        stem = stem.get(..end).unwrap_or_default().trim_end();
    }
    let stem = if stem.is_empty() || is_windows_device_name(stem) {
        "course"
    } else {
        stem
    };
    format!("{stem}.{PACK_EXTENSION}")
}

/// Windows refuses `CON`, `nul.txt`, `Com1.notes` and the like as file
/// names: the part before the first dot names a device.
fn is_windows_device_name(stem: &str) -> bool {
    let device = stem
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    match device.as_bytes() {
        b"CON" | b"PRN" | b"AUX" | b"NUL" => true,
        [b'C', b'O', b'M', digit] | [b'L', b'P', b'T', digit] => (b'1'..=b'9').contains(digit),
        _ => false,
    }
}

/// Write `bytes` beside `path` and rename over it, so a reader never sees a
/// half-written pack. A failed write removes its temporary file: exports go
/// to folders the user picked, such as a nearly full USB drive.
pub(super) async fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .await
        .map_err(io_error)?;
    let written = write_then_rename(file, &tmp, path, bytes).await;
    if written.is_err() {
        if let Err(error) = tokio::fs::remove_file(&tmp).await {
            tracing::warn!(%error, path = %tmp.display(), "could not remove a partial course pack");
        }
    }
    written
}

async fn write_then_rename(
    mut file: tokio::fs::File,
    tmp: &Path,
    path: &Path,
    bytes: &[u8],
) -> Result<()> {
    use tokio::io::AsyncWriteExt;
    file.write_all(bytes).await.map_err(io_error)?;
    file.sync_all().await.map_err(io_error)?;
    drop(file);
    tokio::fs::rename(tmp, path).await.map_err(io_error)
}

fn has_pack_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            [PACK_EXTENSION, FORMER_PACK_EXTENSION]
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

/// The first of `name`, `name (2)`, `name (3)`, ... that does not exist yet.
/// Anything in the way that is not a regular file stops the export instead.
pub(super) async fn next_free_path(dir: &Path, file_name: &str) -> Result<PathBuf> {
    let file = Path::new(file_name);
    let stem = file
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .ok_or_else(|| invalid("Choose a simple pack filename without a path."))?;
    for attempt in 1..=10_000u32 {
        let name = if attempt == 1 {
            format!("{stem}.{PACK_EXTENSION}")
        } else {
            format!("{stem} ({attempt}).{PACK_EXTENSION}")
        };
        let path = dir.join(name);
        match tokio::fs::symlink_metadata(&path).await {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(path),
            Err(error) => return Err(io_error(error)),
            Ok(meta) if meta.file_type().is_symlink() || !meta.is_file() => {
                return Err(invalid(format!(
                    "{} is in the way and is not a regular pack file.",
                    path.display()
                )));
            }
            Ok(_) => {}
        }
    }
    Err(invalid(
        "Too many packs share this name in the destination folder.",
    ))
}

async fn canonical_app_data(app_data_dir: &Path) -> PathBuf {
    tokio::fs::canonicalize(app_data_dir)
        .await
        .unwrap_or_else(|_| app_data_dir.to_path_buf())
}

async fn require_outside_app_data(
    app_data_dir: &Path,
    chosen: &Path,
    canonical: &Path,
) -> Result<()> {
    let app_data = canonical_app_data(app_data_dir).await;
    if chosen.starts_with(app_data_dir) || canonical.starts_with(&app_data) {
        return Err(invalid(
            "Choose a location outside Sourcework's own data folder, such as Documents or a USB drive.",
        ));
    }
    Ok(())
}

/// The file picked in the native save dialog. The dialog already confirmed
/// replacing an existing file, so an existing pack is replaced; anything else
/// already at that path, or a pack the dialog never named because the
/// extension was added here, is refused rather than overwritten.
pub(super) async fn chosen_file(app_data_dir: &Path, chosen: &Path) -> Result<PathBuf> {
    let name = chosen
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.trim().is_empty())
        .ok_or_else(|| invalid("Choose a file name for the course pack."))?;
    let appended = !has_pack_extension(chosen);
    if appended && tokio::fs::symlink_metadata(chosen).await.is_ok() {
        return Err(invalid(format!(
            "{name} is not a .{PACK_EXTENSION} file; Sourcework will not replace it."
        )));
    }
    let name = if appended {
        format!("{name}.{PACK_EXTENSION}")
    } else {
        name.to_owned()
    };
    let parent = chosen
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(|| invalid("Choose a folder for the course pack."))?;
    let folder = tokio::fs::canonicalize(parent)
        .await
        .map_err(|_| invalid("The chosen folder does not exist."))?;
    if !tokio::fs::metadata(&folder)
        .await
        .map_err(io_error)?
        .is_dir()
    {
        return Err(invalid("The chosen folder is not a folder."));
    }
    require_outside_app_data(app_data_dir, parent, &folder).await?;
    let path = folder.join(&name);
    if let Ok(meta) = tokio::fs::symlink_metadata(&path).await {
        // The dialog asked about the name without the extension, never
        // about this file.
        if appended {
            return Err(invalid(format!(
                "{name} already exists in that folder. Choose another name, or pick that file to replace it."
            )));
        }
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err(invalid(
                "The chosen pack path is a link or a folder; choose a regular file.",
            ));
        }
    }
    Ok(path)
}

/// The folder picked for an export of every course.
pub(super) async fn chosen_folder(app_data_dir: &Path, chosen: &Path) -> Result<PathBuf> {
    let folder = tokio::fs::canonicalize(chosen)
        .await
        .map_err(|_| invalid("The chosen folder does not exist."))?;
    if !tokio::fs::metadata(&folder)
        .await
        .map_err(io_error)?
        .is_dir()
    {
        return Err(invalid("The chosen location is not a folder."));
    }
    require_outside_app_data(app_data_dir, chosen, &folder).await?;
    Ok(folder)
}

/// A fresh `<title>.sourcework-learning` in the app's own pack folder,
/// suffixing ` (2)`, ` (3)`, ... on a name collision.
pub(super) async fn managed_path(managed: &Path, title: &str) -> Result<PathBuf> {
    tokio::fs::create_dir_all(managed).await.map_err(io_error)?;
    let root = tokio::fs::canonicalize(managed).await.map_err(io_error)?;
    let path = next_free_path(&root, &pack_file_name(title)).await?;
    if path.parent() != Some(root.as_path()) {
        return Err(invalid("Pack path escaped its managed directory."));
    }
    Ok(path)
}

/// A pack to import: a regular `.sourcework-learning` (or former
/// `.lattice-learning`) file, never a link, never inside sensitive OS or app
/// data areas (other than `managed_dir`), within the size cap. Opens the file
/// once with `O_NOFOLLOW | O_NONBLOCK` (`open_regular_file_nofollow`) inside a
/// blocking worker and reads at most `MAX_PACK_BYTES + 1` bytes from that open
/// descriptor to prevent symlink-swap TOCTOU, FIFO hangs, and existence/size
/// oracle leaks.
pub(super) async fn read_untrusted(
    path: &Path,
    managed_dir: &Path,
    app_data_dir: &Path,
) -> Result<Vec<u8>> {
    let path = path.to_path_buf();
    let managed_dir = managed_dir.to_path_buf();
    let app_data_dir = app_data_dir.to_path_buf();
    tokio::task::spawn_blocking(move || read_untrusted_sync(&path, &managed_dir, &app_data_dir))
        .await
        .map_err(|error| {
            sourcework_core::shared::error::AppError::InternalError(format!(
                "Learning pack read task failed: {error}"
            ))
        })?
}

fn untrusted_pack_error() -> sourcework_core::shared::error::AppError {
    invalid("Import must be a regular learning-pack file no larger than 1 GiB.")
}

fn read_untrusted_sync(path: &Path, managed_dir: &Path, app_data_dir: &Path) -> Result<Vec<u8>> {
    use sourcework_core::shared::fs::confinement::{confine_to_root, reject_sensitive_path};
    use sourcework_runtime::fs::open_regular_file_nofollow;
    use std::io::Read;

    // Allow packs residing in Sourcework's own managed export folder; for any
    // other path, reject sensitive OS/credential/app-data directories first.
    let in_managed = managed_dir.exists() && confine_to_root(managed_dir, path).is_ok();
    if !in_managed {
        reject_sensitive_path(path, Some(app_data_dir))?;
    }

    // Check extension before touching the filesystem so arbitrary non-pack host
    // paths cannot be probed as an existence or size oracle.
    if !has_pack_extension(path) {
        return Err(untrusted_pack_error());
    }

    let file = open_regular_file_nofollow(path).map_err(|_| untrusted_pack_error())?;
    let metadata = file.metadata().map_err(|_| untrusted_pack_error())?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_PACK_BYTES {
        return Err(untrusted_pack_error());
    }
    // Cap initial reserve at 16 MiB as a growth hint only; Vec grows up to MAX_PACK_BYTES.
    let initial_cap = usize::try_from(metadata.len().min(16 * 1024 * 1024)).unwrap_or(0);
    let mut bytes = Vec::with_capacity(initial_cap);
    file.take(MAX_PACK_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| untrusted_pack_error())?;
    if bytes.is_empty() || bytes.len() as u64 > MAX_PACK_BYTES {
        return Err(untrusted_pack_error());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_failed_write_leaves_no_temporary_file_behind() -> anyhow::Result<()> {
        let elsewhere = tempfile::tempdir()?;
        // The temporary file is written beside the target, then renamed over
        // it; renaming a file over a folder fails after the write succeeded.
        let target = elsewhere.path().join("course.sourcework-learning");
        tokio::fs::create_dir(&target).await?;
        tokio::fs::write(target.join("keep.txt"), b"keep me").await?;
        atomic_write(&target, b"pack")
            .await
            .expect_err("a pack cannot replace a folder");
        let mut names = std::fs::read_dir(elsewhere.path())?
            .map(|entry| entry.map(|entry| entry.file_name()))
            .collect::<std::io::Result<Vec<_>>>()?;
        names.sort();
        assert_eq!(names, ["course.sourcework-learning"]);
        assert_eq!(tokio::fs::read(target.join("keep.txt")).await?, b"keep me");
        Ok(())
    }

    #[tokio::test]
    async fn read_untrusted_rejects_empty_directories_symlinks_wrong_ext_and_sensitive_paths(
    ) -> anyhow::Result<()> {
        let app_data = tempfile::tempdir()?;
        let managed = app_data.path().join("learning-packs");
        tokio::fs::create_dir_all(&managed).await?;
        let dir = tempfile::tempdir()?;

        let empty = dir.path().join("empty.sourcework-learning");
        tokio::fs::write(&empty, b"").await?;
        assert!(read_untrusted(&empty, &managed, app_data.path())
            .await
            .is_err());

        let folder = dir.path().join("folder.sourcework-learning");
        tokio::fs::create_dir(&folder).await?;
        assert!(read_untrusted(&folder, &managed, app_data.path())
            .await
            .is_err());

        let wrong_ext = dir.path().join("secret.txt");
        tokio::fs::write(&wrong_ext, b"not a pack").await?;
        assert!(read_untrusted(&wrong_ext, &managed, app_data.path())
            .await
            .is_err());

        let app_secret = app_data.path().join("sourcework.sourcework-learning");
        tokio::fs::write(&app_secret, b"db bytes").await?;
        assert!(read_untrusted(&app_secret, &managed, app_data.path())
            .await
            .is_err());

        let managed_pack = managed.join("exported.sourcework-learning");
        tokio::fs::write(&managed_pack, b"managed payload").await?;
        assert_eq!(
            read_untrusted(&managed_pack, &managed, app_data.path()).await?,
            b"managed payload"
        );

        let valid = dir.path().join("valid.sourcework-learning");
        tokio::fs::write(&valid, b"payload").await?;
        assert_eq!(
            read_untrusted(&valid, &managed, app_data.path()).await?,
            b"payload"
        );

        #[cfg(unix)]
        {
            let link = dir.path().join("link.sourcework-learning");
            std::os::unix::fs::symlink(&valid, &link)?;
            assert!(read_untrusted(&link, &managed, app_data.path())
                .await
                .is_err());
            assert!(read_untrusted(
                Path::new("/etc/hosts.sourcework-learning"),
                &managed,
                app_data.path()
            )
            .await
            .is_err());
        }
        Ok(())
    }
}
