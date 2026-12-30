//! Read-only views over other slices' tables, for questions about files.
//!
//! - "Which conversations cite this document?": `conversation_documents` is
//!   written by the conversation slice; this is a purpose-built read model over
//!   it, not a second `Conversation` entity, so the Library can answer "where
//!   has this come up?" in one round trip.
//! - "Did Sourcework save this file for the user?": `learning_pack_exports` is
//!   written by the learning slice.

use async_trait::async_trait;
use sqlx::Row;

use sourcework_core::shared::error::{AppError, Result};
use sourcework_core::shared::persistence::{Database, Page};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CitingConversation {
    pub conversation_id: String,
    pub title: String,
    pub updated_at: String,
    pub passage_count: i64,
}

#[async_trait]
pub trait CitingConversationsRepositoryPort: Send + Sync {
    /// Newest first; an unlimited `page` returns every citing conversation.
    async fn find_citing_conversations(
        &self,
        document_id: &str,
        page: Page,
    ) -> Result<Vec<CitingConversation>>;
}

pub struct SqliteCitingConversationsRepository {
    db: Database,
}

impl SqliteCitingConversationsRepository {
    pub fn new(db: Database) -> Self {
        Self { db }
    }
}

#[async_trait]
impl CitingConversationsRepositoryPort for SqliteCitingConversationsRepository {
    async fn find_citing_conversations(
        &self,
        document_id: &str,
        page: Page,
    ) -> Result<Vec<CitingConversation>> {
        let mut read = self.db.begin_read().await?;
        let rows = sqlx::query(
            r#"
            SELECT c.id            AS conversation_id,
                   c.title         AS title,
                   c.updated_at    AS updated_at,
                   COUNT(cd.id)    AS passage_count
            FROM conversation_documents cd
            INNER JOIN conversations c ON c.id = cd.conversation_id
            WHERE cd.document_id = ?
            GROUP BY c.id, c.title, c.updated_at
            ORDER BY c.updated_at DESC
            LIMIT ? OFFSET ?
            "#,
        )
        .bind(document_id)
        .bind(page.sql_limit())
        .bind(page.offset())
        .fetch_all(&mut *read)
        .await
        .map_err(|e| AppError::Database(format!("citing conversations: {}", e)))?;
        read.commit().await?;

        Ok(rows
            .into_iter()
            .map(|row| CitingConversation {
                conversation_id: row.try_get("conversation_id").unwrap_or_default(),
                title: row.try_get("title").unwrap_or_default(),
                updated_at: row.try_get("updated_at").unwrap_or_default(),
                passage_count: row.try_get("passage_count").unwrap_or(0),
            })
            .collect())
    }
}

/// The files Sourcework wrote where the user asked, in any folder.
#[async_trait]
pub trait SavedExportsRepositoryPort: Send + Sync {
    /// Whether Sourcework saved a file to exactly `path`.
    async fn is_export(&self, path: &str) -> Result<bool>;
}

pub struct SqliteSavedExportsRepository {
    db: Database,
}

impl SqliteSavedExportsRepository {
    pub fn new(db: Database) -> Self {
        Self { db }
    }
}

#[async_trait]
impl SavedExportsRepositoryPort for SqliteSavedExportsRepository {
    async fn is_export(&self, path: &str) -> Result<bool> {
        let mut read = self.db.begin_read().await?;
        let is_export = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM learning_pack_exports WHERE destination_path = ?)",
        )
        .bind(path)
        .fetch_one(&mut *read)
        .await
        .map_err(|e| AppError::Database(format!("saved exports: {e}")))?;
        read.commit().await?;
        Ok(is_export)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::file::use_cases::ListCitingConversationsUseCase;
    use sqlx::SqlitePool;
    use std::sync::Arc;

    async fn pool() -> SqlitePool {
        sourcework_core::shared::testing::sqlite::migrated_in_memory()
            .await
            .unwrap()
    }

    async fn insert_document(pool: &SqlitePool, id: &str) {
        sqlx::query(
            r#"
            INSERT INTO documents
                (id, file_path, file_name, file_type, size_bytes, modified_at, checksum, status)
            VALUES (?, ?, ?, 'pdf', 0, '2026-01-01T00:00:00Z', 'sum', 'indexed')
            "#,
        )
        .bind(id)
        .bind(format!("/tmp/{id}.pdf"))
        .bind(format!("{id}.pdf"))
        .execute(pool)
        .await
        .unwrap();
    }

    async fn insert_conversation(pool: &SqlitePool, id: &str, title: &str, updated_at: &str) {
        sqlx::query(
            r#"
            INSERT INTO conversations (id, title, created_at, updated_at)
            VALUES (?, ?, ?, ?)
            "#,
        )
        .bind(id)
        .bind(title)
        .bind(updated_at)
        .bind(updated_at)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn cite(pool: &SqlitePool, conversation_id: &str, document_id: &str, chunk_id: &str) {
        sqlx::query(
            r#"
            INSERT INTO conversation_documents (conversation_id, document_id, chunk_id)
            VALUES (?, ?, ?)
            "#,
        )
        .bind(conversation_id)
        .bind(document_id)
        .bind(chunk_id)
        .execute(pool)
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn groups_by_conversation_newest_first() {
        let pool = pool().await;
        insert_document(&pool, "doc-a").await;
        insert_document(&pool, "doc-b").await;
        insert_conversation(&pool, "conv-old", "Older", "2026-01-01T00:00:00Z").await;
        insert_conversation(&pool, "conv-new", "Newer", "2026-02-01T00:00:00Z").await;
        insert_conversation(&pool, "conv-other", "Other doc", "2026-03-01T00:00:00Z").await;

        cite(&pool, "conv-new", "doc-a", "chunk-1").await;
        cite(&pool, "conv-new", "doc-a", "chunk-2").await;
        cite(&pool, "conv-old", "doc-a", "chunk-3").await;
        cite(&pool, "conv-other", "doc-b", "chunk-4").await;

        let repo = SqliteCitingConversationsRepository::new(Database::new(pool.clone()));
        let rows = repo
            .find_citing_conversations("doc-a", Page::new(Some(10), None).unwrap())
            .await
            .unwrap();

        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].conversation_id, "conv-new");
        assert_eq!(rows[0].passage_count, 2);
        assert_eq!(rows[1].conversation_id, "conv-old");
        assert_eq!(rows[1].passage_count, 1);
    }

    #[tokio::test]
    async fn an_uncited_document_returns_nothing() {
        let pool = pool().await;
        insert_document(&pool, "doc-a").await;
        let repo = SqliteCitingConversationsRepository::new(Database::new(pool.clone()));
        assert!(repo
            .find_citing_conversations("doc-a", Page::new(Some(10), None).unwrap())
            .await
            .unwrap()
            .is_empty());
    }

    #[tokio::test]
    async fn honours_the_limit() {
        let pool = pool().await;
        insert_document(&pool, "doc-a").await;
        for i in 0..5 {
            let id = format!("conv-{i}");
            insert_conversation(&pool, &id, &id, &format!("2026-0{}-01T00:00:00Z", i + 1)).await;
            cite(&pool, &id, "doc-a", &format!("chunk-{i}")).await;
        }
        let repo = SqliteCitingConversationsRepository::new(Database::new(pool.clone()));
        let rows = repo
            .find_citing_conversations("doc-a", Page::new(Some(2), None).unwrap())
            .await
            .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].conversation_id, "conv-4");
    }

    async fn use_case_over(count: usize) -> ListCitingConversationsUseCase {
        let pool = pool().await;
        insert_document(&pool, "doc-a").await;
        for i in 0..count {
            let id = format!("conv-{i}");
            insert_conversation(&pool, &id, &id, &format!("2026-01-01T00:{i:02}:00Z")).await;
            cite(&pool, &id, "doc-a", &format!("chunk-{i}")).await;
        }
        ListCitingConversationsUseCase::new(Arc::new(SqliteCitingConversationsRepository::new(
            Database::new(pool),
        )))
    }

    #[tokio::test]
    async fn no_limit_lists_every_citing_conversation() {
        let use_case = use_case_over(11).await;
        let rows = use_case.execute("doc-a".into(), None).await.unwrap();
        assert_eq!(rows.len(), 11);
    }

    #[tokio::test]
    async fn a_limit_above_fifty_is_honoured() {
        let use_case = use_case_over(60).await;
        let rows = use_case.execute("doc-a".into(), Some(60)).await.unwrap();
        assert_eq!(rows.len(), 60);
    }

    #[tokio::test]
    async fn a_limit_of_zero_is_refused() {
        let use_case = use_case_over(3).await;
        let refused = use_case.execute("doc-a".into(), Some(0)).await;
        assert!(matches!(refused, Err(AppError::InvalidInput(_))));
    }

    #[tokio::test]
    async fn an_exported_course_is_known_by_the_path_it_was_saved_to() {
        use sourcework_core::shared::testing::sqlite::migrated_in_memory;
        use sourcework_learning::pack_repository::LearningPackRepository;
        use sourcework_learning::portability_dto::{
            ExportLearningPackRequestDto, LearningPackExportOptionsDto,
        };
        use sourcework_learning::repository::LearningRepository;

        let db = Database::new(migrated_in_memory().await.unwrap());
        let data = tempfile::tempdir().unwrap();
        let course = sourcework_learning::test_support::fixture();
        let repository = LearningRepository::new(db.clone());
        repository.create(&course).await.unwrap();
        let courses = LearningPackRepository::new(
            db.clone(),
            data.path().join("learning-packs"),
            data.path().to_path_buf(),
        );
        let workspace = courses
            .export(&ExportLearningPackRequestDto {
                operation_id: uuid::Uuid::new_v4().to_string(),
                program_id: course.summary.id,
                options: LearningPackExportOptionsDto {
                    include_evidence: false,
                    include_practical_artifacts: false,
                    include_source_bodies: false,
                    source_body_redistribution_confirmed: false,
                },
            })
            .await
            .unwrap();
        let saved_to = &workspace.exports[0].destination_path;

        let exports = SqliteSavedExportsRepository::new(db);
        assert!(exports.is_export(saved_to).await.unwrap());
        let folder = data.path().join("learning-packs");
        assert!(!exports.is_export(&folder.to_string_lossy()).await.unwrap());
    }
}
