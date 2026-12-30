//! SQLite FTS5 text search behind [`TextSearchPort`].
//!
//! The scoped sibling of [`BM25Search`]: same indexes, same term handling
//! (both go through [`strict_tokenize`]), but this one applies workspace and
//! document scope inside the SQL and reports the port's DTO. Chat retrieval
//! needs the scoping; direct search needs the richer document metadata. Only
//! direct search honours hand-written FTS5 syntax; chat queries never do.
//!
//! [`BM25Search`]: crate::search::engine::bm25::BM25Search

use async_trait::async_trait;
use sourcework_core::application::contracts::search::SearchResultRecord;
use sourcework_core::application::ports::TextSearchPort;
use sourcework_core::shared::error::Result;
use sourcework_core::shared::persistence::Database;
use sourcework_core::shared::text::fts_query::{strict_tokenize, HEADER_BM25_WEIGHT};
use std::collections::HashSet;

/// SQLite-based text search implementation using FTS5
///
/// Uses the chunks_fts and chunks_trigram virtual tables, which are kept in
/// sync with text_chunks by triggers (see the schema migration). They hold
/// words but no text: a hit's rowid leads to its passage through
/// chunk_fts_rowids.
pub struct SqliteTextSearch {
    database: Database,
    header_weight: f64,
}

impl SqliteTextSearch {
    /// Create a new SQLite text search instance
    pub fn new(database: Database) -> Self {
        Self {
            database,
            header_weight: HEADER_BM25_WEIGHT,
        }
    }

    /// Weigh the header column by `weight` instead of
    /// [`HEADER_BM25_WEIGHT`]. The retrieval evaluation sweeps it;
    /// the application never calls this.
    #[must_use]
    pub fn with_header_weight(mut self, weight: f64) -> Self {
        self.header_weight = weight;
        self
    }
}

#[async_trait]
impl TextSearchPort for SqliteTextSearch {
    async fn search(&self, query: &str, top_k: usize) -> Result<Vec<SearchResultRecord>> {
        self.search_scoped(query, top_k, None, None).await
    }

    async fn search_scoped(
        &self,
        query: &str,
        top_k: usize,
        space_id: Option<&str>,
        allowed_document_ids: Option<&HashSet<String>>,
    ) -> Result<Vec<SearchResultRecord>> {
        // Never the raw passthrough `normalize` allows. Every query here is a
        // chat message, a planner rewrite or a model's tool call, so a quote in
        // `Explain "attention" in the paper` is prose, not a phrase operator:
        // passed through, it became an AND over every word and found nothing.
        let Some(normalized) = strict_tokenize(query) else {
            return Ok(Vec::new());
        };

        if allowed_document_ids.is_some_and(HashSet::is_empty) || top_k == 0 {
            return Ok(Vec::new());
        }
        let mut results = super::repository::scoped_hits(
            &self.database,
            self.header_weight,
            &normalized,
            top_k,
            space_id,
            allowed_document_ids,
        )
        .await?;
        if let Some(scope) = allowed_document_ids {
            results.retain(|result| scope.contains(&result.doc_id));
        }
        if results.len() > top_k {
            results.truncate(top_k);
        }
        Ok(results)
    }

    async fn index_document(&self, _id: &str, _content: &str) -> Result<()> {
        // No-op: both FTS5 tables are synced by the text_chunks triggers.
        Ok(())
    }

    async fn index_batch(&self, _documents: &[(&str, &str)]) -> Result<()> {
        // No-op: both FTS5 tables are synced by the text_chunks triggers.
        Ok(())
    }

    async fn remove_document(&self, _id: &str) -> Result<()> {
        // No-op: both FTS5 tables are synced by the text_chunks triggers.
        Ok(())
    }

    async fn clear(&self) -> Result<()> {
        // Both chunk-level indexes, or the next query answers from a stale one.
        super::repository::clear_chunk_indexes(&self.database).await
    }

    async fn count(&self) -> Result<usize> {
        super::repository::chunk_index_count(&self.database).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sourcework_core::shared::testing::sqlite::migrated_in_memory;
    use sqlx::SqlitePool;

    /// A library of one-passage documents, each given as the passage's id, the
    /// document's id and the text.
    async fn library(passages: &[(&str, &str, &str)]) -> SqlitePool {
        let pool = migrated_in_memory().await.unwrap();
        for (passage, document, content) in passages {
            sqlx::query(
                "INSERT INTO documents (id, file_path, file_name, size_bytes, modified_at, checksum)
                 VALUES (?1, '/' || ?1, ?1, 1, CURRENT_TIMESTAMP, ?1)",
            )
            .bind(document)
            .execute(&pool)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO text_chunks (id, document_id, content, chunk_index) VALUES (?, ?, ?, 0)",
            )
            .bind(passage)
            .bind(document)
            .bind(content)
            .execute(&pool)
            .await
            .unwrap();
        }
        pool
    }

    async fn corpus() -> SqlitePool {
        library(&[
            (
                "a",
                "doc-a",
                "Incident ERR-4012 raised in 2026 after a 429 response",
            ),
            (
                "b",
                "doc-b",
                "日本語サポート時間。担当チームは月曜日から金曜日まで対応します。",
            ),
            ("c", "doc-c", "Политика хранения резервных копий"),
            (
                "d",
                "doc-d",
                "El horario de atención en español incluye los sábados",
            ),
        ])
        .await
    }

    #[tokio::test]
    async fn selected_document_filter_runs_before_limit() {
        let pool = library(&[
            ("a", "other", "patent"),
            ("b", "selected", "patent manual introduction"),
        ])
        .await;
        sqlx::raw_sql(
            "INSERT INTO conversation_spaces (id, name) VALUES ('space', 'Space');
             INSERT INTO document_space_memberships (document_id, space_id)
             VALUES ('other', 'space'), ('selected', 'space');",
        )
        .execute(&pool)
        .await
        .unwrap();
        let search = SqliteTextSearch::new(Database::new(pool));
        let allowed = HashSet::from(["selected".into()]);
        for space in [None, Some("space")] {
            let hits = search
                .search_scoped("patent", 1, space, Some(&allowed))
                .await
                .unwrap();
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].doc_id, "selected");
        }
        assert!(search
            .search_scoped("patent", 1, Some("other_space"), Some(&allowed))
            .await
            .unwrap()
            .is_empty());
        assert!(search
            .search_scoped("patent", 1, None, Some(&HashSet::new()))
            .await
            .unwrap()
            .is_empty());
    }

    /// A space's whole document list arrives here as the allow-list, so it
    /// must not cost one SQL variable per document: SQLite allows 32,766.
    #[tokio::test]
    async fn an_allow_list_larger_than_sqlites_variable_limit_still_searches() {
        let pool = library(&[("a", "other", "patent"), ("b", "doc-7", "patent manual")]).await;
        let allowed: HashSet<String> = (0..40_000).map(|n| format!("doc-{n}")).collect();

        let hits = SqliteTextSearch::new(Database::new(pool))
            .search_scoped("patent", 5, None, Some(&allowed))
            .await
            .unwrap();

        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].doc_id, "doc-7");
    }

    /// From a real turn: markdown emphasis made the query look like explicit
    /// FTS syntax, FTS5 read `- The` as a column filter, and the keyword branch
    /// failed with "no such column: The" instead of falling back.
    #[tokio::test]
    async fn prose_that_fts5_reads_as_a_column_filter_still_searches() {
        let pool = library(&[("a", "silo", "a giant underground structure of many levels")]).await;
        let search = SqliteTextSearch::new(Database::new(pool));

        let hits = search
            .search_scoped(
                "The world and its rules - The Silo is a giant underground structure of **144 levels**",
                5,
                None,
                None,
            )
            .await
            .unwrap();

        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].doc_id, "silo");
    }

    #[tokio::test]
    async fn a_vault_wide_search_leaves_chat_attachments_out_before_the_limit() {
        let pool = library(&[
            ("a", "attached", "patent patent patent"),
            ("l", "library", "patent manual"),
        ])
        .await;
        sqlx::query(
            "UPDATE documents SET owner_conversation_id = 'some-chat' WHERE id = 'attached'",
        )
        .execute(&pool)
        .await
        .unwrap();
        let search = SqliteTextSearch::new(Database::new(pool));

        let vault_wide = search.search_scoped("patent", 1, None, None).await.unwrap();
        assert_eq!(vault_wide.len(), 1);
        assert_eq!(vault_wide[0].doc_id, "library");

        let allowed = HashSet::from(["attached".to_owned()]);
        let chat = search
            .search_scoped("patent", 1, None, Some(&allowed))
            .await
            .unwrap();
        assert_eq!(chat[0].doc_id, "attached");
    }

    async fn top(query: &str) -> Option<String> {
        let search = SqliteTextSearch::new(Database::new(corpus().await));
        search
            .search_scoped(query, 5, None, None)
            .await
            .unwrap()
            .first()
            .map(|hit| hit.doc_id.clone())
    }

    #[tokio::test]
    async fn numeric_cyrillic_and_accented_queries_all_reach_the_index() {
        assert_eq!(top("4012").await.as_deref(), Some("doc-a"));
        assert_eq!(top("429").await.as_deref(), Some("doc-a"));
        assert_eq!(top("политика хранения").await.as_deref(), Some("doc-c"));
        assert_eq!(top("horario español").await.as_deref(), Some("doc-d"));
    }

    #[tokio::test]
    async fn a_japanese_substring_query_uses_the_trigram_index() {
        assert_eq!(top("日本語サポート").await.as_deref(), Some("doc-b"));
        assert_eq!(top("金曜日").await.as_deref(), Some("doc-b"));
    }

    #[tokio::test]
    async fn hostile_and_empty_queries_do_not_error() {
        let search = SqliteTextSearch::new(Database::new(corpus().await));
        for query in [
            "",
            "  ",
            "!!!",
            "incident\" OR chunks_fts MATCH \"response",
            "alpha NEAR(beta gamma) AND NOT delta",
            "col:value -minus (paren)",
        ] {
            let hits = search.search_scoped(query, 5, None, None).await;
            assert!(hits.is_ok(), "query {query:?} errored: {hits:?}");
        }
    }

    /// A quote in a chat question is prose. Taken as FTS syntax, the question
    /// became an AND over every word and the keyword branch found nothing.
    #[tokio::test]
    async fn a_quoted_word_in_a_question_does_not_turn_the_query_into_an_and() {
        assert_eq!(
            top("Explain \"4012\" in the incident report")
                .await
                .as_deref(),
            Some("doc-a")
        );
    }

    /// The header column is weighed on its own: the same word counts for more
    /// in a chunk's context prefix than in its body at the shipped weight, and
    /// the weight applies to `header`, not to `content`.
    #[tokio::test]
    async fn the_header_column_carries_its_own_weight() {
        let pool = library(&[
            ("titled", "doc-titled", "quarterly figures for the region"),
            (
                "body",
                "doc-body",
                "retention quarterly figures for the region",
            ),
            ("other", "doc-other", "unrelated words"),
        ])
        .await;
        for (passage, prefix) in [
            ("titled", "Retention handbook"),
            ("body", "Regional notes"),
            ("other", "Misc"),
        ] {
            sqlx::query("UPDATE text_chunks SET context_prefix = ? WHERE id = ?")
                .bind(prefix)
                .bind(passage)
                .execute(&pool)
                .await
                .unwrap();
        }
        let db = Database::new(pool.clone());
        let first = |search: SqliteTextSearch| async move {
            search
                .search_scoped("retention", 5, None, None)
                .await
                .unwrap()[0]
                .doc_id
                .clone()
        };
        assert_eq!(first(SqliteTextSearch::new(db.clone())).await, "doc-titled");
        assert_eq!(
            first(SqliteTextSearch::new(db.clone()).with_header_weight(0.25)).await,
            "doc-body"
        );
    }

    #[tokio::test]
    async fn clearing_empties_both_indexes() {
        let pool = corpus().await;
        let search = SqliteTextSearch::new(Database::new(pool.clone()));
        search.clear().await.unwrap();
        assert!(search
            .search_scoped("incident", 5, None, None)
            .await
            .unwrap()
            .is_empty());
        assert!(search
            .search_scoped("日本語サポート", 5, None, None)
            .await
            .unwrap()
            .is_empty());
    }

    /// Writing to the library goes on after a clear: a passage the indexes no
    /// longer have can still be changed and deleted.
    #[tokio::test]
    async fn a_passage_can_be_changed_and_deleted_after_a_clear() {
        let pool = corpus().await;
        let search = SqliteTextSearch::new(Database::new(pool.clone()));
        search.clear().await.unwrap();
        assert_eq!(search.count().await.unwrap(), 0);

        sqlx::query("UPDATE text_chunks SET content = 'zirconium' WHERE id = 'a'")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM text_chunks WHERE id = 'b'")
            .execute(&pool)
            .await
            .unwrap();

        let hits = search.search("zirconium", 5).await.unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].chunk_id, "a");
        assert_eq!(search.count().await.unwrap(), 1);
    }

    #[tokio::test]
    async fn clearing_leaves_the_words_index_alone_when_the_trigram_index_cannot_be_cleared() {
        let pool = library(&[("a", "doc-a", "alpha")]).await;
        sqlx::query("DROP TABLE chunks_trigram")
            .execute(&pool)
            .await
            .unwrap();
        let search = SqliteTextSearch::new(Database::new(pool));

        assert!(search.clear().await.is_err());

        assert_eq!(search.count().await.unwrap(), 1);
    }
}
