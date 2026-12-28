//! SQLite storage maintenance helpers (incremental vacuum slices and
//! page-cache memory shrinking).
//!
//! Kept in its own module so each single-statement non-transactional PRAGMA on
//! [`Database`] stays outside transaction units while orchestration lives here.
//!
//! No full `VACUUM` runs on its own: it rewrites the whole library while
//! holding the only writer. New databases are created with
//! `auto_vacuum = INCREMENTAL`; in an older one SQLite reuses free pages.

use tokio_util::sync::CancellationToken;

use super::{Database, PersistenceError};

/// Reclaim the freelist in 256-page (~1 MiB) incremental vacuum slices, each
/// its own write turn, yielding between them so interactive writers get in.
/// Runs until no free page is left, a slice frees nothing, or `cancel` fires.
/// A database without `auto_vacuum = INCREMENTAL` is left alone. Returns the
/// number of slices run.
pub async fn run_incremental_vacuum_slices(
    db: &Database,
    cancel: &CancellationToken,
) -> Result<usize, PersistenceError> {
    let mut ran = 0usize;
    let mut previous = i64::MAX;
    while !cancel.is_cancelled() {
        let (_, freelist_count, auto_vacuum_mode) = db.storage_stats().await?;
        // 2 == INCREMENTAL
        if auto_vacuum_mode != 2 || freelist_count <= 0 || freelist_count >= previous {
            break;
        }
        previous = freelist_count;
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

        let slices = run_incremental_vacuum_slices(&db, &CancellationToken::new())
            .await
            .unwrap();
        assert!(slices >= 1);

        let (_, free_after, _) = db.storage_stats().await.unwrap();
        assert_eq!(free_after, 0, "the pass drains the freelist");

        let (busy, _, _) = db.wal_checkpoint_truncate().await.unwrap();
        assert_eq!(busy, 0);
        shrink_memory(&db).await.unwrap();
        db.close().await;
    }
}
