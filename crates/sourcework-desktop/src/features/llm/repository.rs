use sourcework_core::shared::error::Result;
use sourcework_runtime::persistence::Database;

pub async fn chat_model_row(
    db: &Database,
    conversation_id: &str,
) -> Result<Option<(Option<String>, String)>> {
    let mut read = db.begin_read().await?;
    let row = sqlx::query_as("SELECT model_choice, title FROM conversations WHERE id = ?")
        .bind(conversation_id)
        .fetch_optional(&mut *read)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    read.commit().await?;
    Ok(row)
}
