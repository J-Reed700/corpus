//! Library catalog adapter for the unified `CorpusSource` surface.
//!
//! Implements strictly `CorpusCatalogPort` (Interface Segregation Principle):
//! Library folders continue to be browsed, read, and searched through the
//! dedicated Library vault surface, while this adapter exposes user local
//! watched folders from `FileLibraryPort::indexed_folders()` into the unified
//! source catalog with honest capability flags:
//! - Excludes internal `.sourcework/files`, `web-archive`, and `web-snapshots`
//!   directories (and any path owned by `ArticleArchive`) from
//!   `open_in_explorer` and `root_path`.
//! - Performs all filesystem canonicalization and existence checks on
//!   `tokio::task::spawn_blocking` (zero blocking disk I/O on the async runtime).

use async_trait::async_trait;
use sourcework_core::application::contracts::corpus::{CorpusIndexSummaryDto, CorpusSourceDto};
use sourcework_core::application::contracts::file_library::IndexedFolder;
use sourcework_core::application::ports::corpus::CorpusCatalogPort;
use sourcework_core::application::ports::file_library::FileLibraryPort;
use sourcework_core::domain::corpus::{CorpusCapabilities, CorpusIndexState, CorpusSourceId};
use sourcework_core::domain::ports::article_archive::ArticleArchive;
use sourcework_core::shared::fs::{folder_name, roots};
use sourcework_core::shared::{AppError, Result};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

/// Provider identifier for Library watched-folder corpus sources.
pub const PROVIDER_ID: &str = "library";

/// Catalog-only corpus source adapter backed by Library watched folders.
pub struct LibraryCorpusAdapter {
    file_library: Arc<dyn FileLibraryPort>,
    web_archive: Arc<dyn ArticleArchive>,
}

impl LibraryCorpusAdapter {
    pub fn new(
        file_library: Arc<dyn FileLibraryPort>,
        web_archive: Arc<dyn ArticleArchive>,
    ) -> Self {
        Self {
            file_library,
            web_archive,
        }
    }
}

/// Capability profile honestly reflecting what `LibraryCorpusAdapter` supports:
/// catalog exposure + Library vault metadata + optional "Open in Explorer" for
/// real user local folders, while browsing/reading/searching stays on the
/// dedicated Library surface (`browseable = readable = searchable = false`).
const fn library_folder_capabilities(
    is_user_local_folder: bool,
    exists: bool,
) -> CorpusCapabilities {
    CorpusCapabilities {
        browseable: false,
        readable: false,
        searchable: false,
        in_vault_search: true,
        open_in_explorer: is_user_local_folder && exists,
        reveal_in_file_manager: false,
        supports_collections: true,
        supports_spaces: true,
        supports_neighborhood: true,
        has_web_items: false,
        renamable: true,
        deletable: true,
    }
}

fn is_internal_app_folder(web_archive: &dyn ArticleArchive, raw: &Path, canonical: &Path) -> bool {
    if web_archive.owns(raw) || web_archive.owns(canonical) {
        return true;
    }
    let internal_roots = [
        roots::library_root().ok(),
        roots::web_archive_root().ok(),
        roots::web_snapshots_root().ok(),
    ];
    for root in internal_roots.into_iter().flatten() {
        let root_canonical = std::fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
        if raw.starts_with(&root)
            || canonical.starts_with(&root_canonical)
            || canonical.starts_with(&root)
        {
            return true;
        }
    }
    has_internal_sourcework_segment(raw) || has_internal_sourcework_segment(canonical)
}

fn canonicalize_or_self(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn has_internal_sourcework_segment(path: &Path) -> bool {
    let mut prev_sourcework = false;
    for component in path.components() {
        if let Component::Normal(segment) = component {
            let name = segment.to_string_lossy();
            if prev_sourcework && matches!(name.as_ref(), "files" | "web-archive" | "web-snapshots")
            {
                return true;
            }
            prev_sourcework = name == ".sourcework";
        } else {
            prev_sourcework = false;
        }
    }
    false
}

fn folder_index_state(folder: &IndexedFolder) -> CorpusIndexState {
    if folder.document_count > 0 {
        CorpusIndexState::Indexed
    } else {
        CorpusIndexState::NotIndexed
    }
}

#[async_trait]
impl CorpusCatalogPort for LibraryCorpusAdapter {
    fn provider_id(&self) -> &'static str {
        PROVIDER_ID
    }

    async fn list_sources(&self) -> Result<Vec<CorpusSourceDto>> {
        let folders = self.file_library.indexed_folders().await?;
        let web_archive = Arc::clone(&self.web_archive);
        tokio::task::spawn_blocking(move || {
            let mut sources = Vec::with_capacity(folders.len());
            for folder in folders {
                let raw_path = Path::new(&folder.path);
                let canonical = canonicalize_or_self(raw_path);
                let canonical_str = canonical.to_string_lossy().into_owned();
                let exists = canonical.is_dir();
                let is_user_local_folder =
                    !is_internal_app_folder(web_archive.as_ref(), raw_path, &canonical);
                let capabilities = library_folder_capabilities(is_user_local_folder, exists);
                let id = CorpusSourceId::from_canonical_root(PROVIDER_ID, &canonical_str);
                let entry_count = u64::try_from(folder.document_count).unwrap_or(0);
                let files_total = u32::try_from(folder.document_count).unwrap_or(u32::MAX);
                let state = folder_index_state(&folder);

                sources.push(CorpusSourceDto {
                    id,
                    provider: PROVIDER_ID.to_string(),
                    name: folder_name(raw_path),
                    display_path: folder.path.clone(),
                    root_path: (is_user_local_folder && exists).then_some(canonical_str),
                    exists,
                    pinned: false,
                    entry_count,
                    last_activity_at: folder.last_indexed_at,
                    index_status: CorpusIndexSummaryDto {
                        state,
                        files_total,
                        files_indexed: files_total,
                        passages_total: 0,
                        passages_embedded: 0,
                        eta_seconds: None,
                        message: None,
                    },
                    capabilities,
                });
            }
            sources
        })
        .await
        .map_err(|error| {
            AppError::InternalError(format!("Failed to list library corpus sources: {error}"))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sourcework_core::application::contracts::file_library::IndexingActivity;
    use sourcework_core::domain::ports::article_archive::SavedArticle;

    struct StubFileLibrary {
        folders: Vec<IndexedFolder>,
    }

    #[async_trait]
    impl FileLibraryPort for StubFileLibrary {
        async fn indexed_folders(&self) -> Result<Vec<IndexedFolder>> {
            Ok(self.folders.clone())
        }

        async fn folder_documents(&self, _folder: &str) -> Result<Vec<String>> {
            Ok(Vec::new())
        }

        async fn indexing_activities(&self, _limit: usize) -> Result<Vec<IndexingActivity>> {
            Ok(Vec::new())
        }
    }

    struct StubArticleArchive {
        owned_prefix: PathBuf,
    }

    #[async_trait]
    impl ArticleArchive for StubArticleArchive {
        async fn delete_article(&self, _path: &Path) -> Result<()> {
            Ok(())
        }

        fn owns(&self, path: &Path) -> bool {
            path.starts_with(&self.owned_prefix)
        }

        fn is_saved_article(&self, _path: &Path) -> bool {
            false
        }

        async fn saved_article(&self, _path: &Path) -> Option<SavedArticle> {
            None
        }
    }

    fn folder(path: &Path, count: i64, last_indexed_at: Option<&str>) -> IndexedFolder {
        IndexedFolder {
            path: path.to_string_lossy().into_owned(),
            document_count: count,
            last_indexed_at: last_indexed_at.map(str::to_string),
        }
    }

    #[tokio::test]
    async fn lists_user_local_internal_and_missing_folders_with_honest_capabilities() {
        let temp = tempfile::tempdir().unwrap();
        let canonical_temp = std::fs::canonicalize(temp.path()).unwrap();

        let user_dir = canonical_temp.join("notes");
        let internal_files = canonical_temp.join(".sourcework").join("files");
        let internal_archive = canonical_temp.join(".sourcework").join("web-archive");
        let internal_snapshots = canonical_temp.join(".sourcework").join("web-snapshots");
        let custom_archive = canonical_temp.join("custom-archive");
        let missing_dir = canonical_temp.join("deleted-folder");

        std::fs::create_dir_all(&user_dir).unwrap();
        std::fs::create_dir_all(&internal_files).unwrap();
        std::fs::create_dir_all(&internal_archive).unwrap();
        std::fs::create_dir_all(&internal_snapshots).unwrap();
        std::fs::create_dir_all(&custom_archive).unwrap();

        let adapter = LibraryCorpusAdapter::new(
            Arc::new(StubFileLibrary {
                folders: vec![
                    folder(&user_dir, 12, Some("2026-04-02T12:00:00Z")),
                    folder(&internal_files, 3, None),
                    folder(&internal_archive, 4, None),
                    folder(&internal_snapshots, 2, None),
                    folder(&custom_archive, 1, None),
                    folder(&missing_dir, 0, None),
                ],
            }),
            Arc::new(StubArticleArchive {
                owned_prefix: custom_archive.clone(),
            }),
        );

        let sources = adapter.list_sources().await.unwrap();
        assert_eq!(sources.len(), 6);

        // 1. User local folder: deterministic ID, open_in_explorer = true, catalog-only flags.
        let user = &sources[0];
        let expected_id =
            CorpusSourceId::from_canonical_root(PROVIDER_ID, &user_dir.to_string_lossy());
        assert_eq!(user.id, expected_id);
        assert_eq!(user.provider, PROVIDER_ID);
        assert_eq!(user.name, "notes");
        assert!(user.exists);
        assert_eq!(
            user.root_path.as_deref(),
            Some(user_dir.to_string_lossy().as_ref())
        );
        assert_eq!(user.entry_count, 12);
        assert_eq!(
            user.last_activity_at.as_deref(),
            Some("2026-04-02T12:00:00Z")
        );
        assert_eq!(user.index_status.state, CorpusIndexState::Indexed);
        assert!(!user.capabilities.browseable);
        assert!(!user.capabilities.readable);
        assert!(!user.capabilities.searchable);
        assert!(!user.capabilities.reveal_in_file_manager);
        assert!(user.capabilities.in_vault_search);
        assert!(user.capabilities.open_in_explorer);
        assert!(user.capabilities.supports_collections);
        assert!(user.capabilities.supports_spaces);
        assert!(user.capabilities.supports_neighborhood);

        // 2. Internal `.sourcework/*` and `ArticleArchive`-owned folders: never exposed to Explorer.
        for internal in &sources[1..5] {
            assert!(internal.exists);
            assert!(internal.root_path.is_none());
            assert!(!internal.capabilities.open_in_explorer);
            assert!(internal.capabilities.in_vault_search);
            assert!(!internal.capabilities.browseable);
            assert!(!internal.capabilities.readable);
            assert!(!internal.capabilities.searchable);
            assert!(!internal.capabilities.reveal_in_file_manager);
        }

        // 3. Missing folder on disk: exists = false, open_in_explorer = false, root_path = None.
        let missing = &sources[5];
        assert!(!missing.exists);
        assert!(missing.root_path.is_none());
        assert!(!missing.capabilities.open_in_explorer);
        assert!(missing.capabilities.in_vault_search);
        assert_eq!(missing.index_status.state, CorpusIndexState::NotIndexed);
        assert_eq!(missing.last_activity_at, None);
    }
}
