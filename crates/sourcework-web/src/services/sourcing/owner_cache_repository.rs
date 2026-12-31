//! The persistent half of the owner cache: `sourcing_owner_cache`.
use sourcework_runtime::persistence::Database;
use sqlx::Row;

pub(super) struct CachedOwnerRow {
    pub origins_json: String,
    pub resolved_by: Option<String>,
    pub updated_at: i64,
}

pub(super) async fn find(
    db: &Database,
    cache_key: &str,
) -> Result<Option<CachedOwnerRow>, sqlx::Error> {
    let mut read = db.begin_read().await?;
    let row = sqlx::query(
        "SELECT origins_json, resolved_by, updated_at FROM sourcing_owner_cache WHERE cache_key = ?",
    )
    .bind(cache_key)
    .fetch_optional(&mut *read)
    .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    read.commit().await?;
    Ok(row.map(|row| CachedOwnerRow {
        origins_json: row.get("origins_json"),
        resolved_by: row.get("resolved_by"),
        updated_at: row.get("updated_at"),
    }))
}

pub(super) async fn upsert(
    db: &Database,
    cache_key: &str,
    subject_name: &str,
    subject_kind: &str,
    origins_json: &str,
    resolved_by: &str,
    updated_at: i64,
) -> Result<(), sqlx::Error> {
    let mut tx = db.begin_write().await?;
    sqlx::query(
        r#"INSERT INTO sourcing_owner_cache
           (cache_key, subject_name, subject_kind, origins_json, resolved_by, updated_at)
           VALUES (?, ?, ?, ?, ?, ?)
           ON CONFLICT(cache_key) DO UPDATE SET
               origins_json = excluded.origins_json,
               resolved_by = excluded.resolved_by,
               updated_at = excluded.updated_at"#,
    )
    .bind(cache_key)
    .bind(subject_name)
    .bind(subject_kind)
    .bind(origins_json)
    .bind(resolved_by)
    .bind(updated_at)
    .execute(&mut *tx)
    .await
    .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    tx.commit().await?;
    Ok(())
}

/// Deletes one bounded batch of `sourcing_owner_cache` rows whose `updated_at`
/// Unix-seconds timestamp is strictly older than `cutoff_unix_secs`.
pub async fn prune_expired_batch(
    db: &Database,
    cutoff_unix_secs: i64,
    batch_size: i64,
) -> Result<u64, sqlx::Error> {
    if batch_size <= 0 {
        return Ok(0);
    }
    let mut tx = db.begin_write().await?;
    let result = sqlx::query(
        "DELETE FROM sourcing_owner_cache \
         WHERE rowid IN (\
             SELECT rowid FROM sourcing_owner_cache \
             WHERE updated_at < ? \
             ORDER BY updated_at ASC \
             LIMIT ?\
         )",
    )
    .bind(cutoff_unix_secs)
    .bind(batch_size)
    .execute(&mut *tx)
    .await
    .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    tx.commit().await?;
    Ok(result.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn prune_expired_batch_removes_only_rows_older_than_cutoff() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect(":memory:")
            .await
            .unwrap();
        sqlx::query(
            "CREATE TABLE sourcing_owner_cache (
                cache_key TEXT PRIMARY KEY,
                subject_name TEXT NOT NULL,
                subject_kind TEXT NOT NULL,
                origins_json TEXT NOT NULL,
                resolved_by TEXT,
                updated_at INTEGER NOT NULL
            )",
        )
        .execute(&pool)
        .await
        .unwrap();
        let db = Database::new(pool);

        upsert(&db, "old-1", "a", "org", "[]", "wikidata", 100)
            .await
            .unwrap();
        upsert(&db, "old-2", "b", "org", "[]", "wikidata", 200)
            .await
            .unwrap();
        upsert(&db, "fresh", "c", "org", "[]", "wikidata", 500)
            .await
            .unwrap();

        let first = prune_expired_batch(&db, 300, 1).await.unwrap();
        assert_eq!(first, 1);
        let second = prune_expired_batch(&db, 300, 10).await.unwrap();
        assert_eq!(second, 1);
        let third = prune_expired_batch(&db, 300, 10).await.unwrap();
        assert_eq!(third, 0);

        assert!(find(&db, "old-1").await.unwrap().is_none());
        assert!(find(&db, "old-2").await.unwrap().is_none());
        assert!(find(&db, "fresh").await.unwrap().is_some());
    }
}
