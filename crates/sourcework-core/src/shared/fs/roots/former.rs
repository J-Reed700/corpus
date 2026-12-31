//! Where the app kept things while it was called Lattice, for the one-time
//! move to today's names. Nothing else may look here: once a library has been
//! moved, only the names in the parent module exist.

use std::path::{Path, PathBuf};

use super::{moved_home, uses_the_users_home, APP_ID, HOME_FOLDER, VAULT_FOLDER};

const FORMER_APP_ID: &str = "tech.lattice.app";
const FORMER_HOME_FOLDER: &str = ".lattice";
const FORMER_VAULT_FOLDER: &str = "Lattice";
const FORMER_SHARED_FOLDER: &str = "lattice";
const SHARED_FOLDER: &str = "sourcework";

/// A folder that has a new name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderMove {
    pub from: PathBuf,
    pub to: PathBuf,
}

impl FolderMove {
    fn within(parent: &Path, from: &str, to: &str) -> Self {
        Self {
            from: parent.join(from),
            to: parent.join(to),
        }
    }

    /// The same move as paths read once links above the folder are resolved,
    /// as the app saves some of them, if that is any different.
    pub fn resolved(&self) -> Option<Self> {
        let parent = self.from.parent()?.canonicalize().ok()?;
        let resolved = Self {
            from: parent.join(self.from.file_name()?),
            to: parent.join(self.to.file_name()?),
        };
        (resolved != *self).then_some(resolved)
    }
}

/// The app's own folders. None for a process that keeps to a home of its own:
/// whoever chose that folder named it.
pub fn app_folders() -> Vec<FolderMove> {
    if moved_home().is_some() || !uses_the_users_home() {
        return Vec::new();
    }
    let mut moves: Vec<FolderMove> = dirs::home_dir()
        .map(|home| FolderMove::within(&home, FORMER_HOME_FOLDER, HOME_FOLDER))
        .into_iter()
        .collect();
    // Models are looked up under `$HOME/.cache` on every system, everything
    // else under the system's own cache folder; on Linux they are the same.
    let model_caches = ["HOME", "USERPROFILE"]
        .into_iter()
        .filter_map(std::env::var_os)
        .filter(|home| !home.is_empty())
        .map(|home| PathBuf::from(home).join(".cache"));
    for cache in model_caches.chain(dirs::cache_dir()) {
        let shared = FolderMove::within(&cache, FORMER_SHARED_FOLDER, SHARED_FOLDER);
        if !moves.contains(&shared) {
            moves.push(shared);
        }
    }
    moves
}

/// The folders the system names after the app's id: the app data directory, the
/// web view's storage and caches. None for a process that is not the app or was
/// told where to keep its data; `SOURCEWORK_HOME` moves none of them.
pub fn id_folders() -> Vec<FolderMove> {
    if !uses_the_users_home() {
        return Vec::new();
    }
    all_id_folders()
}

/// Where the app data directory at `dir` is now, if `dir` is its former place.
pub fn id_folder_now(dir: &Path) -> Option<PathBuf> {
    id_folder_now_in(dir, &all_id_folders())
}

fn id_folder_now_in(dir: &Path, folders: &[FolderMove]) -> Option<PathBuf> {
    let dir_canonical = canonicalize_or_normalize(dir);
    folders
        .iter()
        .find(|folder| {
            paths_match(&folder.from, dir)
                || folder
                    .resolved()
                    .is_some_and(|resolved| paths_match(&resolved.from, dir))
                || dir_canonical.as_ref().is_some_and(|canon| {
                    canonicalize_or_normalize(&folder.from)
                        .as_ref()
                        .is_some_and(|from_canon| paths_match(from_canon, canon))
                })
        })
        .map(|folder| folder.to.clone())
}

fn canonicalize_or_normalize(path: &Path) -> Option<PathBuf> {
    if let Ok(canon) = std::fs::canonicalize(path) {
        return Some(canon);
    }
    let parent = path.parent()?;
    let name = path.file_name()?;
    let canon_parent = std::fs::canonicalize(parent).ok()?;
    Some(canon_parent.join(name))
}

/// Windows tells no upper case from lower in a path.
fn paths_match(a: &Path, b: &Path) -> bool {
    a == b
        || (cfg!(windows)
            && matches!((a.to_str(), b.to_str()), (Some(a), Some(b)) if a.eq_ignore_ascii_case(b)))
}

fn all_id_folders() -> Vec<FolderMove> {
    let web_view = cfg!(target_os = "macos")
        .then(dirs::home_dir)
        .flatten()
        .map(|home| home.join("Library").join("WebKit"));
    let mut moves = Vec::new();
    for parent in [
        dirs::data_dir(),
        dirs::data_local_dir(),
        web_view,
        dirs::cache_dir(),
    ]
    .into_iter()
    .flatten()
    {
        let folder = FolderMove::within(&parent, FORMER_APP_ID, APP_ID);
        if !moves.contains(&folder) {
            moves.push(folder);
        }
    }
    moves
}

/// The markdown vault nobody chose a folder for.
pub fn default_vault() -> Option<FolderMove> {
    let parent = match moved_home() {
        Some(home) => home,
        None if uses_the_users_home() => dirs::home_dir()?,
        None => return None,
    };
    Some(FolderMove::within(
        &parent,
        FORMER_VAULT_FOLDER,
        VAULT_FOLDER,
    ))
}

/// The log folder, moved before the first line is written.
pub fn logs() -> Option<FolderMove> {
    if moved_home().is_some() || !uses_the_users_home() {
        return None;
    }
    let data = dirs::data_local_dir()?;
    Some(FolderMove {
        from: data.join(FORMER_SHARED_FOLDER).join("logs"),
        to: data.join(SHARED_FOLDER).join("logs"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_folder_now_matches_direct_and_canonical_paths() {
        let dir = tempfile::tempdir().unwrap();
        let former = dir.path().join(FORMER_APP_ID);
        let current = dir.path().join(APP_ID);
        std::fs::create_dir_all(&former).unwrap();
        let moves = [FolderMove {
            from: former.clone(),
            to: current.clone(),
        }];

        assert_eq!(id_folder_now_in(&former, &moves), Some(current.clone()));
        // Relative traversal through `.` and `..` still resolves to the former folder.
        let dot_path = dir.path().join(".").join(FORMER_APP_ID);
        assert_eq!(id_folder_now_in(&dot_path, &moves), Some(current.clone()));
        assert_eq!(id_folder_now_in(&current, &moves), None);
    }
}
