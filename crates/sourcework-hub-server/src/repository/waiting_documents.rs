//! Hub documents that were saved to the library but are not indexed yet.
//!
//! The list the indexer works from lasts only as long as the app, so after a
//! restart these rows are all that says which documents are still waiting.

use crate::scope::now_utc_millis;
use sourcework_core::shared::error::{AppError, Result};
use sourcework_runtime::persistence::Database;

/// A saved document that search cannot find yet.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct WaitingDocument {
    pub id: String,
    pub file_path: String,
}

/// The Hub documents no run has indexed or given up on, longest waiting first.
///
/// Only a document that came through a Hub has a provenance row. One attached
/// to a chat is indexed by that chat.
pub async fn waiting_documents(db: &Database) -> Result<Vec<WaitingDocument>> {
    let mut tx = db.begin_read().await?;
    Ok(sqlx::query_as(
        "SELECT d.id, d.file_path \
         FROM documents d \
         JOIN document_provenance p ON p.document_id = d.id \
         WHERE d.status = 'pending' AND d.owner_conversation_id IS NULL \
         ORDER BY d.updated_at, d.id",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(sourcework_runtime::persistence::PersistenceError::from)?)
}

/// Records that a waiting document's file cannot be indexed, so later launches
/// leave it alone. A Hub that sends the document again still has it retried.
pub async fn mark_failed(db: &Database, document_id: &str, reason: &AppError) -> Result<()> {
    let mut tx = db.begin_write().await?;
    sqlx::query(
        "UPDATE documents \
         SET status = 'failed', error_message = ?, updated_at = ? \
         WHERE id = ? AND status = 'pending'",
    )
    .bind(reason.to_string())
    .bind(now_utc_millis())
    .bind(document_id)
    .execute(&mut *tx)
    .await
    .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    tx.commit().await?;
    Ok(())
}
