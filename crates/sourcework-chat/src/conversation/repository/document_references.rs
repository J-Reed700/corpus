//! Documents linked to a conversation, and the space memberships they imply.

use super::ConversationRepository;
use crate::conversation::repository::mapper::{DocumentReferenceMapper, DocumentReferenceModel};
use sourcework_core::domain::conversation::DocumentReference;
use sourcework_core::shared::error::{AppError, Result};
use sqlx::SqliteConnection;

impl ConversationRepository {
    /// Links documents to a conversation, all in one transaction: an answer
    /// draws on more than a hundred passages, and a transaction for each of them
    /// is time its reader waits.
    pub async fn add_document_references(
        &self,
        conversation_id: &str,
        references: &[DocumentReference],
    ) -> Result<u64> {
        if references.is_empty() {
            return Ok(0);
        }
        let rows: Vec<_> = references
            .iter()
            .map(|reference| {
                serde_json::json!([
                    reference.document_id,
                    reference.chunk_id,
                    reference.relevance_score,
                    reference.added_at.to_rfc3339(),
                ])
            })
            .collect();
        let rows = serde_json::to_string(&rows)?;

        // Both inserts commit together, so a library document linked to the
        // conversation is also a member of its space. Private conversation
        // attachments (`owner_conversation_id IS NOT NULL`) stay scoped to
        // their owning conversation until explicitly filed into the library.
        let mut tx = self.db.begin_write().await.map_err(|e| {
            AppError::Database(format!(
                "Failed to open tx for add_document_references: {}",
                e
            ))
        })?;

        // A document can be deleted while the answer that found it is written.
        // It is left out here, or its missing row would refuse all the others.
        let linked = sqlx::query(
            r#"
            INSERT INTO conversation_documents (conversation_id, document_id, chunk_id, relevance_score, added_at)
            SELECT ?, json_extract(found.value, '$[0]'), json_extract(found.value, '$[1]'),
                   json_extract(found.value, '$[2]'), json_extract(found.value, '$[3]')
            FROM json_each(?) found
            WHERE EXISTS (SELECT 1 FROM documents d WHERE d.id = json_extract(found.value, '$[0]'))
            ORDER BY found.key
            ON CONFLICT(conversation_id, chunk_id) DO UPDATE SET
                added_at = excluded.added_at,
                relevance_score = COALESCE(excluded.relevance_score, relevance_score)
            "#,
        )
        .bind(conversation_id)
        .bind(&rows)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::Database(format!("Failed to add document references: {}", e)))?
        .rows_affected();

        sqlx::query(
            r#"
            INSERT OR IGNORE INTO document_space_memberships (document_id, space_id, created_at)
            SELECT d.id, c.space_id, json_extract(found.value, '$[3]')
            FROM conversations c
            CROSS JOIN json_each(?) found
            CROSS JOIN documents d ON d.id = json_extract(found.value, '$[0]')
            WHERE c.id = ?
              AND c.space_id IS NOT NULL
              AND TRIM(c.space_id) <> ''
              AND d.owner_conversation_id IS NULL
            "#,
        )
        .bind(&rows)
        .bind(conversation_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            AppError::Database(format!(
                "Failed to add document-space memberships for references: {}",
                e
            ))
        })?;

        tx.commit().await.map_err(|e| {
            AppError::Database(format!("Failed to commit add_document_references: {}", e))
        })?;

        Ok(linked)
    }

    pub async fn get_document_references(
        &self,
        conversation_id: &str,
    ) -> Result<Vec<DocumentReference>> {
        let mut read =
            self.db.begin_read().await.map_err(|e| {
                AppError::Database(format!("Failed to get document references: {}", e))
            })?;
        let references = document_references_of(&mut read, conversation_id).await?;
        read.commit().await?;
        Ok(references)
    }
}

pub(super) async fn document_references_of(
    connection: &mut SqliteConnection,
    conversation_id: &str,
) -> Result<Vec<DocumentReference>> {
    let db_models = sqlx::query_as::<_, DocumentReferenceModel>(
        r#"
            SELECT document_id, chunk_id, relevance_score, added_at
            FROM conversation_documents
            WHERE conversation_id = ?
            ORDER BY added_at ASC
            "#,
    )
    .bind(conversation_id)
    .fetch_all(connection)
    .await
    .map_err(|e| AppError::Database(format!("Failed to get document references: {}", e)))?;

    Ok(DocumentReferenceMapper::to_entities(&db_models))
}
