//! Contextualized chunk storage operations.

use super::checksum::calculate_checksum;
use super::chunks::{extract_mentions_from_texts, insert_embeddings_in_tx, upsert_document_row};
use crate::engine::error::{IndexingError, Result};
use chrono::Utc;
use sourcework_core::application::ports::StoredIngestedDocument;
use sourcework_core::domain::models::embedding_defaults::DEFAULT_EMBEDDING_MODEL_NAME;
use sourcework_core::domain::ports::article_archive::ArticleArchive;
use sourcework_core::domain::value_objects::ContextualizedChunk;
use sourcework_core::shared::fs::path::path_to_string;
use sourcework_runtime::persistence::bind_limit::rows_per_statement;
use sourcework_runtime::persistence::{Database, WriteTx};
use sourcework_store::mentions::{ExtractedMention, MentionRepository};
use std::path::Path;
use uuid::Uuid;

/// File facts read before a write unit opens.
pub struct DocumentFacts {
    pub file_name: String,
    file_path: String,
    size_bytes: i64,
    modified_at_str: String,
    checksum: String,
}

/// Read the name, size, modification time and checksum of a document's file.
pub async fn read_document_facts(
    archive: &dyn ArticleArchive,
    path: &Path,
) -> Result<DocumentFacts> {
    let file_name = match archive
        .saved_article(path)
        .await
        .and_then(|article| article.title)
    {
        Some(title) => title,
        None => path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown")
            .to_string(),
    };

    let file_path = path_to_string(path).map_err(|e| IndexingError::FileRead {
        path: path.display().to_string(),
        reason: format!("Invalid path encoding: {}", e),
    })?;

    let metadata = tokio::fs::metadata(path)
        .await
        .map_err(|e| IndexingError::FileRead {
            path: path.display().to_string(),
            reason: e.to_string(),
        })?;

    let size_bytes = metadata.len() as i64;

    let modified_at = metadata
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let checksum = calculate_checksum(path).await?;

    let modified_at_str = chrono::DateTime::from_timestamp(modified_at as i64, 0)
        .map(|dt| dt.to_rfc3339())
        .unwrap_or_else(|| {
            tracing::warn!("Invalid timestamp {}, using current time", modified_at);
            Utc::now().to_rfc3339()
        });

    Ok(DocumentFacts {
        file_name,
        file_path,
        size_bytes,
        modified_at_str,
        checksum,
    })
}

/// Insert contextualized chunks, embeddings under `model_name`, and mentions
/// in one transaction. Returns the previous chunk IDs replaced on upsert.
async fn insert_chunks_embeddings_and_mentions(
    tx: &mut WriteTx,
    doc_id: &str,
    chunks: &[ContextualizedChunk],
    embeddings: &[Vec<f32>],
    model_name: &str,
    mentions: &[ExtractedMention],
    created_at: &str,
) -> Result<Vec<String>> {
    use sqlx::QueryBuilder;

    let replaced_chunk_ids: Vec<String> =
        sqlx::query_scalar("SELECT id FROM text_chunks WHERE document_id = ?")
            .bind(doc_id)
            .fetch_all(&mut **tx)
            .await
            .map_err(sourcework_runtime::persistence::PersistenceError::from)?;

    sqlx::query("DELETE FROM text_chunks WHERE document_id = ?")
        .bind(doc_id)
        .execute(&mut **tx)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;

    if !chunks.is_empty() {
        if embeddings.len() != chunks.len() {
            return Err(IndexingError::InvalidData(format!(
                "Chunk/embedding count mismatch: {} chunks vs {} embeddings",
                chunks.len(),
                embeddings.len()
            )));
        }

        let chunk_ids: Vec<String> = (0..chunks.len())
            .map(|_| Uuid::new_v4().to_string())
            .collect();

        const CHUNK_ROWS_PER_INSERT: usize = rows_per_statement(7, 0);
        for (batch_idx, chunk_slice) in chunks.chunks(CHUNK_ROWS_PER_INSERT).enumerate() {
            let base = batch_idx * CHUNK_ROWS_PER_INSERT;
            let mut qb = QueryBuilder::new(
                "INSERT INTO text_chunks (id, document_id, content, context_prefix, chunk_index, start_char, end_char) ",
            );
            qb.push_values(chunk_slice.iter().enumerate(), |mut b, (offset, chunk)| {
                let idx = base + offset;
                let chunk_id = chunk_ids.get(idx).map(String::as_str).unwrap_or_default();
                b.push_bind(chunk_id)
                    .push_bind(doc_id)
                    .push_bind(&chunk.original_content)
                    .push_bind(&chunk.context_prefix)
                    .push_bind(idx as i32)
                    .push_bind(chunk.start_idx as i32)
                    .push_bind(chunk.end_idx as i32);
            });
            qb.build()
                .execute(&mut **tx)
                .await
                .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
        }

        insert_embeddings_in_tx(tx, &chunk_ids, embeddings, model_name, created_at).await?;
    }

    MentionRepository::store_extracted_mentions_in(tx, doc_id, mentions)
        .await
        .map_err(|e| IndexingError::InvalidData(format!("mentions for {doc_id}: {e}")))?;

    Ok(replaced_chunk_ids)
}

/// Store document with contextualized chunks under an explicit `model_identity`,
/// returning both the persisted document ID and any prior chunk IDs replaced on upsert.
pub async fn store_document_with_context_for_model_replacing(
    db: &Database,
    archive: &dyn ArticleArchive,
    path: &Path,
    mime_type: &str,
    chunks: Vec<ContextualizedChunk>,
    embeddings: Vec<Vec<f32>>,
    model_identity: &str,
) -> Result<StoredIngestedDocument> {
    if chunks.len() != embeddings.len() {
        return Err(IndexingError::InvalidConfig(format!(
            "Chunks and embeddings must have same length: {} chunks vs {} embeddings",
            chunks.len(),
            embeddings.len()
        )));
    }

    let facts = read_document_facts(archive, path).await?;
    // Run mention regex extraction before acquiring the global SQLite write lock.
    let mentions =
        extract_mentions_from_texts(chunks.iter().map(|chunk| chunk.original_content.as_str()));
    let indexed_at = Utc::now().to_rfc3339();
    let generated_id = Uuid::new_v4().to_string();

    let mut tx = db.begin_write().await?;
    let doc_id = upsert_document_row(
        &mut tx,
        &generated_id,
        &facts.file_path,
        &facts.file_name,
        mime_type,
        facts.size_bytes,
        &facts.modified_at_str,
        &indexed_at,
        &facts.checksum,
    )
    .await?;
    if doc_id != generated_id {
        tracing::debug!(
            generated = %generated_id,
            actual = %doc_id,
            path = %facts.file_path,
            "re-indexing existing document; binding chunks to the existing row id"
        );
    }

    let replaced_chunk_ids = insert_chunks_embeddings_and_mentions(
        &mut tx,
        &doc_id,
        &chunks,
        &embeddings,
        model_identity,
        &mentions,
        &indexed_at,
    )
    .await?;

    tx.commit().await?;
    Ok(StoredIngestedDocument {
        document_id: doc_id,
        replaced_chunk_ids,
    })
}

/// Store document with contextualized chunks under an explicit `model_identity`.
pub async fn store_document_with_context_for_model(
    db: &Database,
    archive: &dyn ArticleArchive,
    path: &Path,
    mime_type: &str,
    chunks: Vec<ContextualizedChunk>,
    embeddings: Vec<Vec<f32>>,
    model_identity: &str,
) -> Result<String> {
    store_document_with_context_for_model_replacing(
        db,
        archive,
        path,
        mime_type,
        chunks,
        embeddings,
        model_identity,
    )
    .await
    .map(|stored| stored.document_id)
}

/// Store document with contextualized chunks using the default embedding model name.
pub async fn store_document_with_context(
    db: &Database,
    archive: &dyn ArticleArchive,
    path: &Path,
    mime_type: &str,
    chunks: Vec<ContextualizedChunk>,
    embeddings: Vec<Vec<f32>>,
) -> Result<String> {
    store_document_with_context_for_model(
        db,
        archive,
        path,
        mime_type,
        chunks,
        embeddings,
        DEFAULT_EMBEDDING_MODEL_NAME,
    )
    .await
}
