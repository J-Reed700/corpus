//! What each file in the user's watched folders became when it was last read.

use std::collections::HashMap;

use sourcework_core::domain::watched_file::{FileStamp, ReadFile};
use sourcework_core::shared::error::Result;
use sourcework_runtime::persistence::Database;

#[derive(Clone)]
pub struct WatchedFileRepository {
    db: Database,
}

#[derive(sqlx::FromRow)]
struct WatchedFileRow {
    path: String,
    size_bytes: i64,
    modified_ms: i64,
    document_id: Option<String>,
}

/// What a document stands for besides one watched file.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct OtherSources {
    /// Watched files with the same content when they were last read, which may
    /// be gone from disk since.
    pub files: Vec<String>,
    /// Whether it is also a mirrored note or a chat's attachment.
    pub in_app: bool,
}

impl WatchedFileRepository {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    /// The records of those of `paths` that have been read before.
    pub async fn find(&self, paths: &[&str]) -> Result<HashMap<String, ReadFile>> {
        let mut read = self.db.begin_read().await?;
        let rows = sqlx::query_as::<_, WatchedFileRow>(
            "SELECT path, size_bytes, modified_ms, document_id FROM watched_files
             WHERE path IN (SELECT value FROM json_each(?))",
        )
        .bind(serde_json::to_string(paths)?)
        .fetch_all(&mut *read)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
        read.commit().await?;
        Ok(rows
            .into_iter()
            .map(|row| {
                let file = ReadFile {
                    stamp: FileStamp {
                        size_bytes: row.size_bytes.cast_unsigned(),
                        modified_ms: row.modified_ms,
                    },
                    document_id: row.document_id,
                };
                (row.path, file)
            })
            .collect())
    }

    /// What else `document_id` stands for besides the file at `path`; nothing
    /// once the document is gone.
    pub async fn other_sources(&self, document_id: &str, path: &str) -> Result<OtherSources> {
        let mut read = self.db.begin_read().await?;
        let in_app = sqlx::query_scalar::<_, bool>(
            "SELECT owner_conversation_id IS NOT NULL
                 OR EXISTS (SELECT 1 FROM vault_note_documents note
                            WHERE note.document_id = documents.id)
             FROM documents WHERE id = ?",
        )
        .bind(document_id)
        .fetch_optional(&mut *read)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
        let sources = match in_app {
            Some(in_app) => OtherSources {
                files: sqlx::query_scalar(
                    "SELECT path FROM watched_files WHERE document_id = ? AND path <> ?",
                )
                .bind(document_id)
                .bind(path)
                .fetch_all(&mut *read)
                .await
                .map_err(sourcework_runtime::persistence::PersistenceError::from)?,
                in_app,
            },
            None => OtherSources::default(),
        };
        read.commit().await?;
        Ok(sources)
    }

    pub async fn save(&self, path: &str, file: &ReadFile) -> Result<()> {
        let mut tx = self.db.begin_write().await?;
        sqlx::query(
            "INSERT INTO watched_files (path, size_bytes, modified_ms, document_id)
             VALUES (?, ?, ?, ?)
             ON CONFLICT(path) DO UPDATE SET
                 size_bytes = excluded.size_bytes,
                 modified_ms = excluded.modified_ms,
                 document_id = excluded.document_id",
        )
        .bind(path)
        .bind(file.stamp.size_bytes.cast_signed())
        .bind(file.stamp.modified_ms)
        .bind(&file.document_id)
        .execute(&mut *tx)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
        tx.commit().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_record_is_found_by_its_path_and_replaced_by_the_next_one() {
        let pool = sourcework_runtime::testing::sqlite::migrated_in_memory()
            .await
            .unwrap();
        let files = WatchedFileRepository::new(Database::new(pool));
        let unreadable = ReadFile {
            stamp: FileStamp {
                size_bytes: 0,
                modified_ms: -5,
            },
            document_id: None,
        };
        let imported = ReadFile {
            stamp: FileStamp {
                size_bytes: 12,
                modified_ms: 7,
            },
            document_id: Some("doc".into()),
        };

        files.save("/notes/a.md", &unreadable).await.unwrap();
        files.save("/notes/b.md", &unreadable).await.unwrap();
        files.save("/notes/a.md", &imported).await.unwrap();

        let found = files.find(&["/notes/a.md", "/notes/new.md"]).await.unwrap();
        assert_eq!(found, HashMap::from([("/notes/a.md".into(), imported)]));
    }
}
