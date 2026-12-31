//! Persistence for derived vectors over conversation messages.
use super::ConversationRepository;
use sourcework_core::shared::error::{AppError, Result};

/// Typed record for persisting a derived embedding vector over a conversation message.
pub struct MemoryVectorRecord<'a> {
    pub conversation_id: &'a str,
    pub vector_id: &'a str,
    pub message_id: &'a str,
    pub role: &'a str,
    pub content: &'a str,
    pub embedding: Vec<u8>,
    pub dimension: i64,
    pub embedding_model: &'a str,
    pub created_at: &'a str,
}

impl ConversationRepository {
    /// Store an embedding only while its source message still matches the
    /// snapshot that was embedded. The single `INSERT ... SELECT` makes the
    /// existence check and write atomic with conversation/message deletion.
    /// A deleted, moved, or edited source selects no row and returns `0`; real
    /// database failures remain errors for the caller to log.
    pub async fn persist_memory_vector_record(
        &self,
        record: MemoryVectorRecord<'_>,
    ) -> Result<u64> {
        let mut tx = self.db.begin_write().await?;
        let result = sqlx::query(
            r#"
            INSERT INTO conversation_memory_vectors (
                id, conversation_id, message_id, role, content,
                embedding, dimension, embedding_model, created_at
            )
            SELECT ?, c.id, m.id, ?, ?, ?, ?, ?, ?
            FROM conversations c
            JOIN conversation_messages m ON m.conversation_id = c.id
            WHERE c.id = ? AND m.id = ? AND m.role = ? AND m.content = ?
            ON CONFLICT(message_id) DO UPDATE SET
                role = excluded.role,
                content = excluded.content,
                embedding = excluded.embedding,
                dimension = excluded.dimension,
                embedding_model = excluded.embedding_model,
                created_at = excluded.created_at
            "#,
        )
        .bind(record.vector_id)
        .bind(record.role)
        .bind(record.content)
        .bind(record.embedding)
        .bind(record.dimension)
        .bind(record.embedding_model)
        .bind(record.created_at)
        .bind(record.conversation_id)
        .bind(record.message_id)
        .bind(record.role)
        .bind(record.content)
        .execute(&mut *tx)
        .await
        .map_err(|error| {
            AppError::Database(format!(
                "Failed to persist conversation memory vector: {error}"
            ))
        })?;

        let affected = result.rows_affected();
        tx.commit().await?;
        Ok(affected)
    }

    /// Legacy positional wrapper for [`Self::persist_memory_vector_record`];
    /// prefer [`Self::persist_memory_vector_record`] with [`MemoryVectorRecord`].
    #[allow(clippy::too_many_arguments)]
    pub async fn persist_memory_vector(
        &self,
        conversation_id: &str,
        vector_id: &str,
        message_id: &str,
        role: &str,
        content: &str,
        embedding: Vec<u8>,
        dimension: i64,
        embedding_model: &str,
        created_at: &str,
    ) -> Result<u64> {
        self.persist_memory_vector_record(MemoryVectorRecord {
            conversation_id,
            vector_id,
            message_id,
            role,
            content,
            embedding,
            dimension,
            embedding_model,
            created_at,
        })
        .await
    }
}
