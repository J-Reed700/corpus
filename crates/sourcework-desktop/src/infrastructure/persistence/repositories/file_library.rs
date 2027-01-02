//! The watched folders and what has been indexed from them.
use sourcework_core::application::contracts::file_library::{IndexedFolder, IndexingActivity};
use sourcework_core::application::ports::file_library::FileLibraryPort;
use sourcework_core::application::ports::SettingsRepositoryPort;
use sourcework_core::shared::error::{AppError, Result};
use sourcework_core::shared::fs::resolved_or_ancestor;
use sourcework_runtime::persistence::{Database, Page};
use std::path::{Path, MAIN_SEPARATOR};
use std::sync::Arc;

/// Each folder in the bound JSON list, in order, with the library documents its
/// files became. The bounds are a range on the primary key of `watched_files`.
const FOLDERS: &str = "SELECT json_extract(folder.value,'$.path') AS path,
        COUNT(DISTINCT d.id) AS document_count, MAX(NULLIF(d.indexed_at,'')) AS last_indexed_at
    FROM json_each(?) folder
    LEFT JOIN watched_files f ON f.path>=json_extract(folder.value,'$.start')
        AND f.path<json_extract(folder.value,'$.end')
    LEFT JOIN documents d ON d.id=f.document_id AND d.owner_conversation_id IS NULL
    GROUP BY folder.key ORDER BY folder.key";

/// A watched folder and the range of `watched_files.path` that is inside it.
#[derive(serde::Serialize)]
struct FolderScope {
    path: String,
    start: String,
    end: String,
}

impl FolderScope {
    /// Files are on record under the folder's resolved path. When a folder is
    /// missing or unmounted, resolve its longest existing ancestor so a
    /// symlinked parent (such as `/var` → `/private/var`) still matches.
    fn of(path: String) -> Self {
        let mut start = resolved_or_ancestor(Path::new(&path))
            .to_str()
            .map(str::to_owned)
            .unwrap_or_else(|| path.clone());
        if !start.ends_with(MAIN_SEPARATOR) {
            start.push(MAIN_SEPARATOR);
        }
        // The character after the separator: everything that starts with
        // `start` sorts before it.
        let mut end = start.clone();
        end.pop();
        end.push(if MAIN_SEPARATOR == '\\' { ']' } else { '0' });
        Self { path, start, end }
    }
}

/// Runs `resolve` where a slow disk holds up nothing else.
async fn off_runtime<T: Send + 'static>(resolve: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(resolve)
        .await
        .map_err(|error| AppError::InternalError(format!("Resolving folders failed: {error}")))
}

pub struct SqliteFileLibrary {
    db: Database,
    settings: Arc<dyn SettingsRepositoryPort>,
}
impl SqliteFileLibrary {
    pub fn new(db: Database, settings: Arc<dyn SettingsRepositoryPort>) -> Self {
        Self { db, settings }
    }
}

#[derive(sqlx::FromRow)]
struct FolderRow {
    path: String,
    document_count: i64,
    last_indexed_at: Option<String>,
}
#[derive(sqlx::FromRow)]
struct ActivityRow {
    id: String,
    file_path: String,
    status: String,
    timestamp: Option<String>,
}

#[async_trait::async_trait]
impl FileLibraryPort for SqliteFileLibrary {
    async fn indexed_folders(&self) -> Result<Vec<IndexedFolder>> {
        let mut paths = self.settings.get_all().await?.indexing.indexed_paths;
        paths.retain(|path| !path.trim().is_empty());
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let scopes: Vec<_> =
            off_runtime(move || paths.into_iter().map(FolderScope::of).collect()).await?;
        let folders = serde_json::to_string(&scopes)?;
        let mut read = self.db.begin_read().await?;
        let rows = sqlx::query_as::<_, FolderRow>(FOLDERS)
            .bind(folders)
            .fetch_all(&mut *read)
            .await
            .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
        read.commit().await?;
        Ok(rows
            .into_iter()
            .map(|row| IndexedFolder {
                path: row.path,
                document_count: row.document_count,
                last_indexed_at: row.last_indexed_at,
            })
            .collect())
    }

    async fn folder_documents(&self, folder: &str) -> Result<Vec<String>> {
        if folder.trim().is_empty() {
            return Ok(Vec::new());
        }
        let folder = folder.to_owned();
        let scope = off_runtime(move || FolderScope::of(folder)).await?;
        let mut read = self.db.begin_read().await?;
        let documents = sqlx::query_scalar(
            "SELECT DISTINCT d.id FROM watched_files f
             JOIN documents d ON d.id = f.document_id
             WHERE f.path >= ? AND f.path < ? AND d.owner_conversation_id IS NULL",
        )
        .bind(scope.start)
        .bind(scope.end)
        .fetch_all(&mut *read)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
        read.commit().await?;
        Ok(documents)
    }

    async fn indexing_activities(&self, limit: usize) -> Result<Vec<IndexingActivity>> {
        let mut read = self.db.begin_read().await?;
        let rows = sqlx::query_as::<_, ActivityRow>("SELECT d.id, d.file_path as file_path, d.status, d.indexed_at as timestamp FROM documents d WHERE d.owner_conversation_id IS NULL ORDER BY d.indexed_at DESC LIMIT ?")
            .bind(Page::first(limit)?.sql_limit()).fetch_all(&mut *read).await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
        read.commit().await?;
        Ok(rows
            .into_iter()
            .map(|row| IndexingActivity {
                id: row.id,
                action: "indexed".into(),
                file_path: row.file_path,
                status: row.status,
                timestamp: row.timestamp.unwrap_or_default(),
                details: None,
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sourcework_core::application::contracts::settings::SettingsDto;
    use sourcework_core::application::ports::settings_port::MockSettingsRepository;
    use sqlx::SqlitePool;
    // Stored paths and prefix bounds use the host's separator.
    use sourcework_core::shared::testing::paths::abs_str;

    /// A library whose watched folders are `folders`, with three documents.
    async fn library(folders: &[String]) -> (SqlitePool, SqliteFileLibrary) {
        let pool = sourcework_runtime::testing::sqlite::migrated_in_memory()
            .await
            .unwrap();
        // Bound rather than inlined: a Windows path is full of backslashes,
        // which are far easier to get wrong inside a SQL literal than as
        // parameters.
        for (id, modified, indexed, status) in [
            ("inside", "2026-01-01", "2026-01-01", "indexed"),
            ("sibling", "2026-01-01", "", "pending"),
            ("other", "2025-01-01", "2025-01-01", "indexed"),
        ] {
            sqlx::query(
                "INSERT INTO documents (id, file_path, file_name, size_bytes, modified_at, indexed_at, checksum, status)
                    VALUES (?1, ?2, ?1, 1, ?3, ?4, 'checksum', ?5)",
            )
            .bind(id)
            .bind(library_copy(id))
            .bind(modified)
            .bind(indexed)
            .bind(status)
            .execute(&pool)
            .await
            .unwrap();
        }
        let mut settings = SettingsDto::default();
        settings.indexing.indexed_paths = folders.to_vec();
        let library = SqliteFileLibrary::new(
            Database::new(pool.clone()),
            Arc::new(MockSettingsRepository::with_settings(settings)),
        );
        (pool, library)
    }

    /// Where the library keeps its own copy: never inside a watched folder.
    fn library_copy(id: &str) -> String {
        abs_str(&format!("library/{id}"))
    }

    async fn record(pool: &SqlitePool, path: &str, document: Option<&str>) {
        sqlx::query(
            "INSERT INTO watched_files (path, size_bytes, modified_ms, document_id)
                VALUES (?, 1, 1, ?)",
        )
        .bind(path)
        .bind(document)
        .execute(pool)
        .await
        .unwrap();
    }

    fn sorted(mut ids: Vec<String>) -> Vec<String> {
        ids.sort();
        ids
    }

    #[tokio::test]
    async fn activity_leaves_out_files_attached_to_a_chat() {
        let (pool, library) = library(&[]).await;
        sqlx::query("INSERT INTO conversations (id, title) VALUES ('chat', 'Chat')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE documents SET owner_conversation_id = 'chat' WHERE id = 'other'")
            .execute(&pool)
            .await
            .unwrap();

        let shown = library.indexing_activities(10).await.unwrap();

        assert_eq!(
            sorted(shown.into_iter().map(|activity| activity.id).collect()),
            ["inside", "sibling"]
        );
    }

    #[tokio::test]
    async fn folders_come_in_settings_order_with_the_documents_their_files_became() {
        let folders = [
            abs_str("vault/a%_"),
            abs_str("empty"),
            abs_str("vault"),
            String::new(),
        ];
        let (pool, library) = library(&folders).await;
        record(&pool, &abs_str("vault/a%_/inside.md"), Some("inside")).await;
        // The same document from a second file counts once.
        record(&pool, &abs_str("vault/a%_/copy.md"), Some("inside")).await;
        record(&pool, &abs_str("vault/abc/sibling.md"), Some("sibling")).await;
        record(&pool, &abs_str("vault/a%_-sibling/other.md"), Some("other")).await;
        // Neither an unreadable file nor one whose document was removed.
        record(&pool, &abs_str("vault/a%_/blank.md"), None).await;
        record(&pool, &abs_str("vault/a%_/gone.md"), Some("removed")).await;

        let found = library.indexed_folders().await.unwrap();

        let found: Vec<_> = found
            .iter()
            .map(|folder| {
                (
                    folder.path.as_str(),
                    folder.document_count,
                    folder.last_indexed_at.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                (folders[0].as_str(), 1, Some("2026-01-01")),
                (folders[1].as_str(), 0, None),
                (folders[2].as_str(), 3, Some("2026-01-01")),
            ]
        );
        assert_eq!(
            library.folder_documents(&folders[0]).await.unwrap(),
            ["inside"]
        );
        assert_eq!(
            sorted(library.folder_documents(&folders[2]).await.unwrap()),
            ["inside", "other", "sibling"]
        );
    }

    #[tokio::test]
    async fn a_document_that_belongs_to_a_chat_is_not_counted() {
        let folder = abs_str("vault");
        let (pool, library) = library(std::slice::from_ref(&folder)).await;
        record(&pool, &abs_str("vault/inside.md"), Some("inside")).await;
        sqlx::query("UPDATE documents SET owner_conversation_id = 'chat' WHERE id = 'inside'")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(
            library.indexed_folders().await.unwrap()[0].document_count,
            0
        );
        assert!(library.folder_documents(&folder).await.unwrap().is_empty());
    }

    /// Files are recorded under the path the file system reports, which is not
    /// how the user may have reached the folder.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_folder_chosen_through_a_symlink_finds_its_files() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real");
        let link = dir.path().join("link");
        std::fs::create_dir(&real).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let link = link.to_str().unwrap().to_owned();
        let (pool, library) = library(std::slice::from_ref(&link)).await;
        let file = sourcework_core::shared::fs::resolved(&real)
            .unwrap()
            .join("inside.md");
        record(&pool, file.to_str().unwrap(), Some("inside")).await;

        let folders = library.indexed_folders().await.unwrap();
        assert_eq!(folders[0].path, link);
        assert_eq!(folders[0].document_count, 1);
        assert_eq!(library.folder_documents(&link).await.unwrap(), ["inside"]);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_missing_folder_under_a_symlinked_parent_still_finds_its_files() {
        let dir = tempfile::tempdir().unwrap();
        let real_parent = dir.path().join("real");
        let link_parent = dir.path().join("link");
        std::fs::create_dir(&real_parent).unwrap();
        std::os::unix::fs::symlink(&real_parent, &link_parent).unwrap();
        let missing = link_parent.join("unmounted");
        let missing_str = missing.to_str().unwrap().to_owned();
        let (pool, library) = library(std::slice::from_ref(&missing_str)).await;
        let recorded = sourcework_core::shared::fs::resolved(&real_parent)
            .unwrap()
            .join("unmounted")
            .join("inside.md");
        record(&pool, recorded.to_str().unwrap(), Some("inside")).await;

        let folders = library.indexed_folders().await.unwrap();
        assert_eq!(folders[0].path, missing_str);
        assert_eq!(folders[0].document_count, 1);
        assert_eq!(
            library.folder_documents(&missing_str).await.unwrap(),
            ["inside"]
        );
    }

    #[tokio::test]
    async fn an_empty_folder_path_returns_no_documents() {
        let (pool, library) = library(&[]).await;
        record(&pool, &abs_str("vault/inside.md"), Some("inside")).await;
        assert!(library.folder_documents("").await.unwrap().is_empty());
        assert!(library.folder_documents("   ").await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn counting_reads_only_the_files_in_each_folder() {
        use sqlx::Row;
        let (pool, _) = library(&[]).await;
        let folders = serde_json::to_string(&[FolderScope::of(abs_str("vault"))]).unwrap();
        let plan = sqlx::query(sqlx::AssertSqlSafe(format!("EXPLAIN QUERY PLAN {FOLDERS}")))
            .bind(folders)
            .fetch_all(&pool)
            .await
            .unwrap();
        let details: Vec<String> = plan.iter().map(|row| row.get("detail")).collect();
        assert!(
            details
                .iter()
                .any(|detail| detail.starts_with("SEARCH f USING PRIMARY KEY (path>? AND path<?)")),
            "{details:?}"
        );
    }

    #[tokio::test]
    async fn activities_use_document_paths_and_handle_pending_documents() {
        let (_, repo) = library(&[]).await;
        assert!(matches!(
            repo.indexing_activities(0).await,
            Err(AppError::InvalidInput(_))
        ));
        let activities = repo.indexing_activities(usize::MAX).await.unwrap();
        assert_eq!(activities.len(), 3);
        assert_eq!(activities[0].file_path, library_copy("inside"));
        assert_eq!(activities[2].status, "pending");
        assert_eq!(activities[2].timestamp, "");
    }

    #[tokio::test]
    async fn an_activity_limit_above_ten_thousand_is_honoured() {
        let (pool, repo) = library(&[]).await;
        sqlx::raw_sql(
            "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x<10001)
             INSERT INTO documents (id, file_path, file_name, size_bytes, modified_at, indexed_at, checksum, status)
             SELECT 'bulk-'||x, '/bulk/'||x, 'bulk', 1, '2026-01-01', '2026-01-01', 'checksum', 'indexed' FROM n",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(
            repo.indexing_activities(10_001).await.unwrap().len(),
            10_001
        );
    }
}
