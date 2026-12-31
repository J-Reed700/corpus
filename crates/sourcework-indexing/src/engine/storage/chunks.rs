//! Text chunk and embedding storage operations.

use super::checksum::calculate_checksum;
use crate::engine::chunker::TextChunk;
use crate::engine::error::{IndexingError, Result};
use chrono::Utc;
use sourcework_core::domain::models::embedding_defaults::DEFAULT_EMBEDDING_MODEL_NAME;
use sourcework_core::shared::fs::path::path_to_string;
use sourcework_runtime::persistence::bind_limit::rows_per_statement;
use sourcework_runtime::persistence::embedding_encoding::{encode_embedding, vector_key};
use sourcework_runtime::persistence::{Database, WriteTx};
use sourcework_store::mentions::{ExtractedMention, MentionRepository};
use std::path::Path;
use uuid::Uuid;

/// SQLite's `SQLITE_MAX_VARIABLE_NUMBER` caps bound parameters per statement
/// (6 columns per `text_chunks` and `text_embeddings` row).
const CHUNK_INSERT_BATCH_ROWS: usize = rows_per_statement(6, 0);

struct PreparedDocument {
    file_name: String,
    file_path: String,
    mime_type: String,
    size_bytes: i64,
    modified_at: u64,
    checksum: String,
    chunks: Vec<TextChunk>,
    embeddings: Vec<Vec<f32>>,
    mentions: Vec<ExtractedMention>,
}

/// Shared document row upsert used by both plain and contextualized
/// ingestion paths. Updates every mutable file metadata column on conflict
/// (matching `sourcework-store::document::ops::write::save_aggregate`) and
/// returns the surviving row id via `RETURNING id`.
#[allow(clippy::too_many_arguments)]
pub(super) async fn upsert_document_row(
    tx: &mut WriteTx,
    doc_id: &str,
    file_path: &str,
    file_name: &str,
    mime_type: &str,
    size_bytes: i64,
    modified_at: &str,
    indexed_at: &str,
    checksum: &str,
) -> Result<String> {
    let actual_id: String = sqlx::query_scalar(
        r#"
        INSERT INTO documents (
            id, file_path, file_name, mime_type,
            size_bytes, modified_at, indexed_at,
            checksum, status
        )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'indexed')
        ON CONFLICT(file_path) DO UPDATE SET
            file_name = excluded.file_name,
            mime_type = excluded.mime_type,
            size_bytes = excluded.size_bytes,
            modified_at = excluded.modified_at,
            indexed_at = excluded.indexed_at,
            checksum = excluded.checksum,
            status = 'indexed',
            updated_at = CURRENT_TIMESTAMP
        RETURNING id
        "#,
    )
    .bind(doc_id)
    .bind(file_path)
    .bind(file_name)
    .bind(mime_type)
    .bind(size_bytes)
    .bind(modified_at)
    .bind(indexed_at)
    .bind(checksum)
    .fetch_one(&mut **tx)
    .await
    .map_err(sourcework_runtime::persistence::PersistenceError::from)?;

    Ok(actual_id)
}

/// Shared batched multi-row `text_embeddings` inserter parameterized by
/// `model_name`, avoiding hardcoded defaults and redundant post-insert UPDATEs.
pub(super) async fn insert_embeddings_in_tx(
    tx: &mut WriteTx,
    chunk_ids: &[String],
    embeddings: &[Vec<f32>],
    model_name: &str,
    created_at: &str,
) -> Result<()> {
    if chunk_ids.len() != embeddings.len() {
        return Err(IndexingError::InvalidData(format!(
            "Chunk/embedding count mismatch: {} chunk ids vs {} embeddings",
            chunk_ids.len(),
            embeddings.len()
        )));
    }
    let pairs: Vec<(&str, &[f32])> = chunk_ids
        .iter()
        .zip(embeddings.iter())
        .map(|(id, emb)| (id.as_str(), emb.as_slice()))
        .collect();
    for batch in pairs.chunks(CHUNK_INSERT_BATCH_ROWS) {
        let mut query = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
            "INSERT INTO text_embeddings (id, chunk_id, embedding, model_name, dimension, created_at) ",
        );
        query.push_values(batch, |mut builder, (chunk_id, embedding)| {
            // Canonical key so delete/rebuild/insert all agree — see
            // `embedding_encoding::vector_key`.
            let embedding_id = vector_key(chunk_id);
            let embedding_bytes = encode_embedding(embedding);
            builder
                .push_bind(embedding_id)
                .push_bind(*chunk_id)
                .push_bind(embedding_bytes)
                .push_bind(model_name)
                .push_bind(embedding.len() as i32)
                .push_bind(created_at);
        });
        query
            .build()
            .execute(&mut **tx)
            .await
            .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    }
    Ok(())
}

/// Extract mentions from chunk text slices before acquiring the SQLite write lock.
pub(super) fn extract_mentions_from_texts<'a>(
    texts: impl ExactSizeIterator<Item = &'a str> + Clone,
) -> Vec<ExtractedMention> {
    if texts.len() == 0 {
        return Vec::new();
    }
    let total_len: usize = texts
        .clone()
        .map(str::len)
        .sum::<usize>()
        .saturating_add(texts.len().saturating_sub(1));
    let mut full_text = String::with_capacity(total_len);
    for (idx, text) in texts.enumerate() {
        if idx > 0 {
            full_text.push(' ');
        }
        full_text.push_str(text);
    }
    MentionRepository::extract_mentions(&full_text)
}

fn extract_document_mentions(chunks: &[TextChunk]) -> Vec<ExtractedMention> {
    extract_mentions_from_texts(chunks.iter().map(|chunk| chunk.text.as_str()))
}

async fn prepare_document(
    path: &Path,
    mime_type: String,
    chunks: Vec<TextChunk>,
    embeddings: Vec<Vec<f32>>,
) -> Result<PreparedDocument> {
    if chunks.len() != embeddings.len() {
        return Err(IndexingError::InvalidConfig(format!(
            "Chunks and embeddings must have same length: {} chunks vs {} embeddings",
            chunks.len(),
            embeddings.len()
        )));
    }

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("unknown")
        .to_string();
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
    // Run mention regex extraction before acquiring the global SQLite write lock.
    let mentions = extract_document_mentions(&chunks);

    Ok(PreparedDocument {
        file_name,
        file_path,
        mime_type,
        size_bytes,
        modified_at,
        checksum,
        chunks,
        embeddings,
        mentions,
    })
}

async fn insert_document_in_tx(tx: &mut WriteTx, prepared: &PreparedDocument) -> Result<String> {
    let doc_id = Uuid::new_v4().to_string();
    let indexed_at = Utc::now().to_rfc3339();
    let modified_at_str = chrono::DateTime::from_timestamp(prepared.modified_at as i64, 0)
        .map(|dt| dt.to_rfc3339())
        .unwrap_or_else(|| {
            tracing::warn!(
                "Invalid timestamp {}, using current time",
                prepared.modified_at
            );
            indexed_at.clone()
        });

    let doc_id = upsert_document_row(
        tx,
        &doc_id,
        &prepared.file_path,
        &prepared.file_name,
        &prepared.mime_type,
        prepared.size_bytes,
        &modified_at_str,
        &indexed_at,
        &prepared.checksum,
    )
    .await?;

    sqlx::query("DELETE FROM text_chunks WHERE document_id = ?")
        .bind(&doc_id)
        .execute(&mut **tx)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;

    let chunk_ids: Vec<String> = (0..prepared.chunks.len())
        .map(|_| Uuid::new_v4().to_string())
        .collect();
    let chunk_rows: Vec<(&str, i32, &TextChunk)> = chunk_ids
        .iter()
        .zip(prepared.chunks.iter())
        .enumerate()
        .map(|(idx, (chunk_id, chunk))| (chunk_id.as_str(), idx as i32, chunk))
        .collect();

    for batch in chunk_rows.chunks(CHUNK_INSERT_BATCH_ROWS) {
        let mut query = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
            "INSERT INTO text_chunks (id, document_id, content, chunk_index, start_char, end_char) ",
        );
        query.push_values(batch, |mut builder, (chunk_id, chunk_index, chunk)| {
            builder
                .push_bind(*chunk_id)
                .push_bind(&doc_id)
                .push_bind(&chunk.text)
                .push_bind(*chunk_index)
                .push_bind(chunk.start_idx as i32)
                .push_bind(chunk.end_idx as i32);
        });
        query
            .build()
            .execute(&mut **tx)
            .await
            .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    }

    insert_embeddings_in_tx(
        tx,
        &chunk_ids,
        &prepared.embeddings,
        DEFAULT_EMBEDDING_MODEL_NAME,
        &indexed_at,
    )
    .await?;

    MentionRepository::store_extracted_mentions_in(tx, &doc_id, &prepared.mentions)
        .await
        .map_err(|e| IndexingError::InvalidData(format!("mentions for {doc_id}: {e}")))?;

    Ok(doc_id)
}

/// Store a document with text chunks and embeddings.
pub async fn store_document(
    db: &Database,
    path: &Path,
    mime_type: &str,
    chunks: Vec<TextChunk>,
    embeddings: Vec<Vec<f32>>,
) -> Result<String> {
    let prepared = prepare_document(path, mime_type.to_string(), chunks, embeddings).await?;
    let mut tx = db.begin_write().await?;
    let doc_id = insert_document_in_tx(&mut tx, &prepared).await?;
    tx.commit().await?;
    Ok(doc_id)
}
