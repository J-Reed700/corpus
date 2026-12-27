//! Bounded SQLite storage maintenance helpers (`auto_vacuum`, incremental
//! vacuum slices, WAL truncation, and page-cache memory shrinking).
//!
//! Kept in its own module so each single-statement non-transactional PRAGMA on
//! [`Database`] stays outside transaction units while orchestration lives here.

use super::{Database, PersistenceError};

/// Default freelist ratio (10%) above which a legacy `auto_vacuum = NONE`
/// database triggers a one-time `VACUUM` to activate `auto_vacuum = INCREMENTAL`.
pub const DEFAULT_VACUUM_FREELIST_RATIO: f64 = 0.10;

/// Minimum number of freelist pages (~1 MiB at 4 KiB/page) required before a
/// legacy `auto_vacuum = NONE` database runs the one-time conversion `VACUUM`.
pub const DEFAULT_MIN_VACUUM_FREELIST_PAGES: i64 = 256;

/// Ensure a database uses `auto_vacuum = INCREMENTAL`, running a one-time
/// `VACUUM` to activate it on legacy `auto_vacuum = NONE` databases only when
/// their freelist warrants reclaiming space. Returns `true` if a full `VACUUM`
/// ran.
pub async fn ensure_incremental_auto_vacuum(
    db: &Database,
    freelist_ratio_threshold: f64,
    min_freelist_pages: i64,
) -> Result<bool, PersistenceError> {
    let (page_count, freelist_count, auto_vacuum_mode) = db.storage_stats().await?;
    // 2 == INCREMENTAL
    if auto_vacuum_mode == 2 {
        return Ok(false);
    }

    db.set_auto_vacuum_incremental().await?;

    // Empty databases take effect immediately without VACUUM.
    if page_count <= 2 {
        return Ok(false);
    }

    let ratio = freelist_count as f64 / page_count as f64;
    if freelist_count >= min_freelist_pages && ratio >= freelist_ratio_threshold {
        tracing::info!(
            page_count,
            freelist_count,
            freelist_ratio = ratio,
            "Running one-time VACUUM to activate SQLite incremental auto_vacuum"
        );
        db.vacuum().await?;
        let _ = db.wal_checkpoint_truncate().await;
        return Ok(true);
    }

    Ok(false)
}

/// Reclaim up to `max_slices` bounded 256-page (`~1 MiB`) incremental vacuum
/// slices while freelist pages remain, yielding between slices so interactive
/// writers are never starved. Returns the number of slices executed.
pub async fn run_incremental_vacuum_slices(
    db: &Database,
    max_slices: usize,
) -> Result<usize, PersistenceError> {
    let mut ran = 0usize;
    for _ in 0..max_slices {
        let (_, freelist_count, auto_vacuum_mode) = db.storage_stats().await?;
        if auto_vacuum_mode != 2 || freelist_count <= 0 {
            break;
        }
        db.incremental_vacuum_slice().await?;
        ran += 1;
        tokio::task::yield_now().await;
    }
    Ok(ran)
}

/// Ask both the writer and a pooled reader connection to release unused SQLite
/// page-cache memory back to the OS allocator.
pub async fn shrink_memory(db: &Database) -> Result<(), PersistenceError> {
    let _ = db.shrink_reader_memory().await;
    db.shrink_writer_memory().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

    #[tokio::test]
    async fn incremental_vacuum_and_wal_checkpoint_reclaim_freelist_pages() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("maint.db");
        let opts = SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true)
            .pragma("journal_mode", "WAL")
            .pragma("auto_vacuum", "INCREMENTAL")
            .pragma("journal_size_limit", "67108864");
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await
            .unwrap();
        let db = Database::new(pool);

        let mut tx = db.begin_write().await.unwrap();
        sqlx::query("CREATE TABLE blobs (id INTEGER PRIMARY KEY, data BLOB NOT NULL)")
            .execute(&mut *tx)
            .await
            .unwrap();
        let payload = vec![0xABu8; 4096];
        for i in 0..200 {
            sqlx::query("INSERT INTO blobs (id, data) VALUES (?, ?)")
                .bind(i)
                .bind(&payload)
                .execute(&mut *tx)
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();

        let mut tx = db.begin_write().await.unwrap();
        sqlx::query("DELETE FROM blobs WHERE id < 180")
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let (_, free_before, mode) = db.storage_stats().await.unwrap();
        assert_eq!(mode, 2);
        assert!(free_before > 0, "deletes must populate freelist");

        let slices = run_incremental_vacuum_slices(&db, 4).await.unwrap();
        assert!(slices >= 1);

        let (_, free_after, _) = db.storage_stats().await.unwrap();
        assert!(
            free_after < free_before,
            "incremental_vacuum must shrink freelist ({free_before} -> {free_after})"
        );

        let (busy, _, _) = db.wal_checkpoint_truncate().await.unwrap();
        assert_eq!(busy, 0);
        shrink_memory(&db).await.unwrap();
        db.close().await;
    }
}
