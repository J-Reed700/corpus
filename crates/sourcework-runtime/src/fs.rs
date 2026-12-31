//! OS-bound safe file openers (`O_NOFOLLOW | O_NONBLOCK` on Unix,
//! `FILE_FLAG_BACKUP_SEMANTICS` on Windows).
//!
//! Separated from `sourcework_core::shared::fs` so pure crates (`sourcework-core`,
//! `sourcework-git`) never depend directly on `libc`.

use sourcework_core::shared::fs::scope::ScopedPath;
use std::path::Path;

/// Opens `path` read-only without following a final symlink and without
/// blocking on FIFOs or device nodes (`O_NOFOLLOW | O_NONBLOCK` on Unix), and
/// verifies on the opened descriptor that it refers to a regular file. Anything
/// else is `InvalidInput`.
///
/// Windows checks for the link before it opens the file, not in one step: the
/// flag that opens a link itself also opens a cloud or deduplicated file
/// without its contents.
pub fn open_regular_file_nofollow(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Without it Windows cannot open a folder at all, and a folder would be
        // "Access is denied" instead of not a file.
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        options.custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
        if std::fs::symlink_metadata(path)?.is_symlink() {
            return Err(not_a_regular_file());
        }
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(not_a_regular_file());
    }
    Ok(file)
}

fn not_a_regular_file() -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        "path is not a regular file",
    )
}

/// Opens a [`ScopedPath`] at its real location for reading with OS-level
/// symlink-swap and FIFO protection.
pub trait ScopedPathOpenExt {
    /// Opens the file at its real location for reading, so what is checked
    /// about it and what is read from it come from one handle and not from
    /// separate lookups of the path.
    ///
    /// Every link on the way was followed when the path was resolved, so a
    /// link at the last step was put there afterwards: on Unix it is refused,
    /// not followed out of the folder. A pipe or a device is opened without
    /// waiting for the other end, and is then told apart by its metadata. A
    /// folder opens like a file; the caller checks `metadata().is_file()`.
    fn open_file(&self) -> std::io::Result<std::fs::File>;
}

impl ScopedPathOpenExt for ScopedPath {
    fn open_file(&self) -> std::io::Result<std::fs::File> {
        let mut options = std::fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // Without it Windows cannot open a folder at all, and a folder
            // would be unreadable instead of not a file.
            const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
            options.custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
        }
        options.open(&self.canonical)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sourcework_core::shared::fs::scope::Scope;

    #[test]
    fn open_regular_file_nofollow_accepts_regular_and_rejects_dir_and_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("doc.txt");
        let subdir = dir.path().join("sub");
        std::fs::write(&file, b"ok").unwrap();
        std::fs::create_dir(&subdir).unwrap();

        assert!(open_regular_file_nofollow(&file).is_ok());
        assert_eq!(
            open_regular_file_nofollow(&subdir).unwrap_err().kind(),
            std::io::ErrorKind::InvalidInput,
            "a folder is not a file on every platform, not an access error"
        );

        #[cfg(unix)]
        {
            let link = dir.path().join("sym.txt");
            std::os::unix::fs::symlink(&file, &link).unwrap();
            assert!(
                open_regular_file_nofollow(&link).is_err(),
                "O_NOFOLLOW must reject symlink target"
            );
        }
    }

    #[test]
    fn a_resolved_file_opens_and_a_folder_opens_to_be_told_apart() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("src")).unwrap();
        std::fs::write(dir.path().join("src/main.rs"), b"fn main() {}\n").unwrap();
        let scope = Scope::open(dir.path().to_str().unwrap()).unwrap();

        let file = scope.resolve("src/main.rs").unwrap().open_file().unwrap();
        assert!(file.metadata().unwrap().is_file());

        let folder = scope.resolve("src").unwrap().open_file().unwrap();
        assert!(!folder.metadata().unwrap().is_file());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_at_the_last_step_is_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let scope = Scope::open(dir.path().to_str().unwrap()).unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret.txt"), b"do not read").unwrap();
        let swapped = scope.root().join("swapped.txt");
        std::os::unix::fs::symlink(outside.path().join("secret.txt"), &swapped).unwrap();

        let resolved = ScopedPath {
            relative: "swapped.txt".to_string(),
            lexical: swapped.clone(),
            canonical: swapped,
        };

        assert!(resolved.open_file().is_err());
    }
}
