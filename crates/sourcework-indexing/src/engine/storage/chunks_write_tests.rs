use super::chunks::store_document;
use crate::engine::chunker::TextChunk;
use sourcework_core::shared::persistence::Database;
use sqlx::SqlitePool;

async fn setup_pool() -> SqlitePool {
    let pool = sourcework_core::shared::testing::sqlite::migrated_in_memory()
        .await
        .unwrap();
    sqlx::query("PRAGMA foreign_keys = ON")
        .execute(&pool)
        .await
        .unwrap();
    pool
}

async fn count(pool: &SqlitePool, table: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {table}")))
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_document_whose_mentions_cannot_be_saved_is_not_stored() {
    let pool = setup_pool().await;
    let db = Database::new(pool.clone());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("note.md");
    let text = "Met @[Alice] about [[Plan]].";
    std::fs::write(&path, text).unwrap();
    sqlx::query(
        "CREATE TRIGGER refuse_mention_links BEFORE INSERT ON document_mentions BEGIN SELECT RAISE(ABORT, 'injected'); END",
    )
    .execute(&pool)
    .await
    .unwrap();
    let chunk = TextChunk {
        text: text.to_string(),
        start_idx: 0,
        end_idx: text.len(),
        token_count: 6,
        document_path: String::new(),
        chunk_index: 0,
    };

    let result = store_document(
        &db,
        &path,
        "text/markdown",
        vec![chunk],
        vec![vec![0.1, 0.2]],
    )
    .await;

    assert!(result.is_err());
    assert_eq!(count(&pool, "documents").await, 0);
    assert_eq!(count(&pool, "text_chunks").await, 0);
}

#[tokio::test]
async fn reindex_updates_file_metadata_and_contextualized_store_persists_mentions_and_model() {
    use super::context::store_document_with_context_for_model;
    use super::documents::get_document_by_path;
    use sourcework_core::domain::ports::article_archive::{ArticleArchive, SavedArticle};
    use sourcework_core::domain::value_objects::ContextualizedChunk;

    struct NoArchive;

    #[async_trait::async_trait]
    impl ArticleArchive for NoArchive {
        async fn delete_article(
            &self,
            _path: &std::path::Path,
        ) -> sourcework_core::shared::error::Result<()> {
            Ok(())
        }

        fn owns(&self, _path: &std::path::Path) -> bool {
            false
        }

        fn is_saved_article(&self, _path: &std::path::Path) -> bool {
            false
        }

        async fn saved_article(&self, _path: &std::path::Path) -> Option<SavedArticle> {
            None
        }
    }

    let pool = setup_pool().await;
    let db = Database::new(pool.clone());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("brief.txt");
    std::fs::write(&path, "short").unwrap();

    // First index via plain `store_document`.
    let first_id = store_document(
        &db,
        &path,
        "text/plain",
        vec![TextChunk {
            text: "short".to_string(),
            start_idx: 0,
            end_idx: 5,
            token_count: 1,
            document_path: String::new(),
            chunk_index: 0,
        }],
        vec![vec![0.1, 0.2]],
    )
    .await
    .unwrap();

    // Overwrite `indexed_at` with a sentinel timestamp so we can verify
    // `get_document_by_path` returns the persisted column, not `Utc::now()`.
    let sentinel_ts = "2020-01-02T03:04:05+00:00";
    sqlx::query("UPDATE documents SET indexed_at = ? WHERE id = ?")
        .bind(sentinel_ts)
        .bind(&first_id)
        .execute(&pool)
        .await
        .unwrap();
    let fetched = get_document_by_path(&db, &path).await.unwrap().unwrap();
    assert_eq!(fetched.indexed_at, sentinel_ts);
    assert_eq!(fetched.size_bytes, 5);
    assert_eq!(fetched.mime_type, "text/plain");

    // Modify file (larger size, new mime_type, mentions) and re-index via
    // contextualized storage with an explicit model identity.
    let updated_text = "Updated longer document mentioning @[Alice] and [[Roadmap]].";
    std::fs::write(&path, updated_text).unwrap();
    let ctx_chunk = ContextualizedChunk {
        original_content: updated_text.to_string(),
        context_prefix: "Context header\n\n".to_string(),
        chunk_index: 0,
        token_count: 10,
        start_idx: 0,
        end_idx: updated_text.len(),
    };
    let second_id = store_document_with_context_for_model(
        &db,
        &NoArchive,
        &path,
        "text/markdown",
        vec![ctx_chunk],
        vec![vec![0.3, 0.4]],
        "custom-embedder:v2",
    )
    .await
    .unwrap();

    assert_eq!(
        second_id, first_id,
        "re-index must preserve existing document id"
    );
    let after = get_document_by_path(&db, &path).await.unwrap().unwrap();
    assert_eq!(after.size_bytes, updated_text.len() as i64);
    assert_eq!(after.mime_type, "text/markdown");
    assert_ne!(after.indexed_at, sentinel_ts);

    let stored_model: String = sqlx::query_scalar(
        "SELECT model_name FROM text_embeddings WHERE chunk_id IN (SELECT id FROM text_chunks WHERE document_id = ?)",
    )
    .bind(&second_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(stored_model, "custom-embedder:v2");

    let mention_links = count(&pool, "document_mentions").await;
    assert!(
        mention_links >= 2,
        "contextualized ingestion must persist extracted mentions; got {mention_links}"
    );
}
