//! Libraries made with the first migration's earlier texts open with their
//! content, in the same tables as any other library.

use std::borrow::Cow;
use std::path::Path;

use sqlx::migrate::{Migration, MigrationType, Migrator};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};
use sqlx::SqlSafeStr;

use super::{EARLIER_CHECKSUMS, FIRST_MIGRATION, KEPT_ORIGINAL, UNFINISHED};
use crate::infrastructure::setup::setup_database;

/// The first texts, from the day the app was published and three days later.
const SCHEMAS: [&str; 2] = [
    include_str!("schemas/2026-09-16.sql"),
    include_str!("schemas/2026-09-19.sql"),
];

const LIBRARY: &str = r#"
    INSERT INTO documents (id, file_path, file_name, size_bytes, modified_at, checksum)
    VALUES ('doc', '/notes/sourdough.md', 'sourdough.md', 10, '2026-09-17', 'sum');
    INSERT INTO text_chunks (id, document_id, chunk_index, content, start_char, end_char)
    VALUES ('passage', 'doc', 0, 'Hydration makes an open crumb', 0, 29);
    UPDATE conversation_spaces SET name = 'Kitchen' WHERE id = 'space_general';
    INSERT INTO conversations (id, title, model_name, message_count)
    VALUES ('chat', 'Bread', 'a-model', 3), ('empty', 'Nothing yet', 'a-model', 0);
    INSERT INTO conversation_messages (id, conversation_id, role, content, created_at)
    VALUES ('z', 'chat', 'user', 'How wet?', '2026-09-17 10:00:00'),
           ('y', 'chat', 'assistant', 'About 75%', '2026-09-17 10:00:00'),
           ('x', 'chat', 'user', 'Thanks', '2026-09-17 10:00:05');
    INSERT INTO daily_notes_workspace (id, title, content) VALUES ('note', 'Monday', 'Fed the starter');
    INSERT INTO models (id, model_name, model_id, model_type, architecture, status, storage_kind)
    VALUES ('m', 'Embedder', 'embedder', 'embedding', 'qwen3', 'completed', 'local_dir');
    -- Only the first text allows this.
    UPDATE OR IGNORE models SET is_active_for_embedding = 1 WHERE id = 'm';
"#;

async fn open(path: &Path) -> SqlitePool {
    SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(path)
                .create_if_missing(true)
                .foreign_keys(true),
        )
        .await
        .unwrap()
}

/// A library as a build with `schema` for its first migration left it.
async fn older_library(path: &Path, schema: &'static str, crlf: bool) {
    let lf = schema.replace("\r\n", "\n");
    let text = if crlf { lf.replace('\n', "\r\n") } else { lf };
    let first = Migration::new(
        FIRST_MIGRATION,
        Cow::Borrowed("init schema"),
        MigrationType::Simple,
        sqlx::AssertSqlSafe(text).into_sql_str(),
        false,
    );
    assert!(EARLIER_CHECKSUMS.contains(&hex::encode(&*first.checksum).as_str()));
    let pool = open(path).await;
    Migrator {
        migrations: Cow::Owned(vec![first]),
        ..Migrator::DEFAULT
    }
    .run(&pool)
    .await
    .unwrap();
    sqlx::raw_sql(LIBRARY).execute(&pool).await.unwrap();
    pool.close().await;
}

/// A library with some content, from the day the app was published.
pub(crate) async fn library_from_16_september(path: &Path) {
    older_library(path, SCHEMAS[0], false).await;
}

/// Every table, index and trigger, as it was created.
async fn schema_of(pool: &SqlitePool) -> Vec<(String, String)> {
    sqlx::query_as(
        "SELECT name, sql FROM sqlite_master WHERE sql IS NOT NULL AND name NOT LIKE 'sqlite~_%' ESCAPE '~' ORDER BY type, name",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn messages(pool: &SqlitePool) -> Vec<(String, String, String)> {
    sqlx::query_as("SELECT id, role, content FROM conversation_messages ORDER BY id")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_library_with_an_earlier_first_schema_opens_with_everything_in_it() {
    let folder = tempfile::tempdir().unwrap();
    let new = folder.path().join("new.db");
    setup_database(new.clone())
        .await
        .unwrap()
        .close()
        .await
        .unwrap();
    let expected_schema = schema_of(&open(&new).await).await;

    for (schema, crlf) in [(SCHEMAS[0], false), (SCHEMAS[0], true), (SCHEMAS[1], false)] {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("library.db");
        older_library(&path, schema, crlf).await;

        setup_database(path.clone())
            .await
            .unwrap()
            .close()
            .await
            .unwrap();

        let pool = open(&path).await;
        assert_eq!(schema_of(&pool).await, expected_schema);
        let messages: Vec<(String, i64)> =
            sqlx::query_as("SELECT content, sequence FROM conversation_messages ORDER BY sequence")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(
            messages,
            [
                ("How wet?".into(), 1),
                ("About 75%".into(), 2),
                ("Thanks".into(), 3)
            ]
        );
        let next: Vec<(String, i64)> =
            sqlx::query_as("SELECT id, next_message_sequence FROM conversations ORDER BY id")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(next, [("chat".into(), 4), ("empty".into(), 1)]);
        for (query, expected) in [
            ("SELECT name FROM conversation_spaces", "Kitchen"),
            ("SELECT content FROM daily_notes_workspace", "Fed the starter"),
            ("SELECT content FROM text_chunks", "Hydration makes an open crumb"),
            (
                "SELECT ids.chunk_id FROM chunks_fts JOIN chunk_fts_rowids ids ON ids.fts_rowid = chunks_fts.rowid \
                 WHERE chunks_fts MATCH 'crumb'",
                "passage",
            ),
            (
                "SELECT content FROM conversation_search_fts WHERE conversation_search_fts MATCH 'wet'",
                "How wet?",
            ),
        ] {
            let found: Vec<String> = sqlx::query_scalar(query).fetch_all(&pool).await.unwrap();
            assert_eq!(found, [expected], "{query}");
        }
        let broken = sqlx::query("PRAGMA foreign_key_check")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert!(broken.is_empty());
        pool.close().await;

        // The original is kept as it was, and a second start does nothing more.
        setup_database(path.clone())
            .await
            .unwrap()
            .close()
            .await
            .unwrap();
        let backups = folder.path().join("backups");
        let kept: Vec<_> = std::fs::read_dir(&backups)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(kept, [KEPT_ORIGINAL]);
        let original = open(&backups.join(KEPT_ORIGINAL)).await;
        let migrations: Vec<i64> = sqlx::query_scalar("SELECT version FROM _sqlx_migrations")
            .fetch_all(&original)
            .await
            .unwrap();
        assert_eq!(migrations, [FIRST_MIGRATION]);
        assert!(!folder.path().join(UNFINISHED).exists());
    }
}

#[tokio::test]
async fn a_conversion_that_fails_leaves_the_library_as_it_was() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("library.db");
    older_library(&path, SCHEMAS[0], false).await;
    let pool = open(&path).await;
    // A row that today's tables refuse.
    sqlx::raw_sql(
        "PRAGMA ignore_check_constraints = ON; \
         UPDATE conversation_messages SET role = 'nobody' WHERE id = 'x'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let before = (schema_of(&pool).await, messages(&pool).await);
    pool.close().await;

    let error = setup_database(path.clone())
        .await
        .err()
        .expect("the row does not fit")
        .to_string();

    assert!(error.contains("conversation_messages"), "{error}");
    assert!(error.contains("Nothing was lost"), "{error}");
    assert!(error.contains(path.to_str().unwrap()), "{error}");
    let pool = open(&path).await;
    assert_eq!((schema_of(&pool).await, messages(&pool).await), before);
    assert!(!folder.path().join(UNFINISHED).exists());
    assert!(!folder.path().join("backups").exists());
}
