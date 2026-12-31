//! The library rows the provenance gate reads.

use sourcework_core::shared::error::Result;
use sourcework_runtime::persistence::Database;
use sqlx::Row;

/// A source version and the library facts about its source.
pub(super) struct VersionRow {
    pub source_id: String,
    pub full_text: String,
    pub acquired_at: i64,
    pub added_by: String,
    pub selection_note: Option<String>,
}

pub(super) async fn version_row(
    database: &Database,
    program_id: &str,
    version_id: &str,
) -> Result<VersionRow> {
    let mut read = database.begin_read().await?;
    let row = sqlx::query(
        "SELECT v.source_id, v.full_text, v.acquired_at, l.added_by, l.selection_note FROM learning_source_versions v JOIN learning_source_library l ON l.id = v.source_id AND l.program_id = v.program_id WHERE v.program_id = ? AND v.id = ?",
    )
    .bind(program_id)
    .bind(version_id)
    .fetch_one(&mut *read)
    .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    read.commit().await?;
    Ok(VersionRow {
        source_id: row
            .try_get("source_id")
            .map_err(sourcework_runtime::persistence::PersistenceError::from)?,
        full_text: row
            .try_get("full_text")
            .map_err(sourcework_runtime::persistence::PersistenceError::from)?,
        acquired_at: row
            .try_get("acquired_at")
            .map_err(sourcework_runtime::persistence::PersistenceError::from)?,
        added_by: row
            .try_get("added_by")
            .map_err(sourcework_runtime::persistence::PersistenceError::from)?,
        selection_note: row
            .try_get("selection_note")
            .map_err(sourcework_runtime::persistence::PersistenceError::from)?,
    })
}
