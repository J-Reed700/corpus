//! Making a note win over the file the vault already has for it, after a
//! restore or a change of folder.
//!
//! The notes folder is not part of the database a restore replaces. Left
//! alone, the next look at the folder would read a restored note with no file
//! as one deleted outside Sourcework, and a file newer than its restored note
//! as an edit to take in, and so undo the restore.

use std::path::Path;

use sourcework_core::shared::error::Result;
use sourcework_runtime::persistence::{open_to_change, Database, PersistenceError, WriteTx};

/// Recorded in `vault_mirror_state.last_mirrored_sha256` in place of a digest:
/// the note came from a backup and its file has not been compared with it yet.
pub const RESTORED_BASELINE: &str = "restored";

/// Queue every note in the database file at `path`, which a restore is about to
/// put in place, to be written to its file. A queued note is neither deleted
/// nor overwritten from the folder. A backup from before the vault recorded
/// its writes has nothing to queue.
pub async fn queue_all_in(path: &Path) -> Result<()> {
    let db = open_to_change(path).await?;
    let outcome = queue_all(&db).await;
    db.close().await;
    outcome
}

async fn queue_all(db: &Database) -> Result<()> {
    let mut tx = db.begin_write().await?;
    queue_all_in_tx(&mut tx).await?;
    tx.commit().await?;
    Ok(())
}

/// Queue every note to be written to its file, and make its text win over a
/// file already there that says something else.
pub async fn queue_all_in_tx(tx: &mut WriteTx) -> Result<()> {
    let can_queue: bool = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM pragma_table_info('vault_write_outbox') \
                 WHERE name IN ('note_id', 'revision', 'mirror_complete', 'retry_at')) = 4 \
            AND EXISTS(SELECT 1 FROM sqlite_master \
                       WHERE type = 'table' AND name = 'daily_notes_workspace')",
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(PersistenceError::from)?;
    if can_queue {
        sqlx::query(
            "INSERT INTO vault_write_outbox(note_id, revision) \
             SELECT id, lower(hex(randomblob(16))) FROM daily_notes_workspace WHERE true \
             ON CONFLICT(note_id) DO UPDATE SET \
                 revision = excluded.revision, mirror_complete = 0, retry_at = 0",
        )
        .execute(&mut **tx)
        .await
        .map_err(PersistenceError::from)?;
        let has_baselines: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master \
                           WHERE type = 'table' AND name = 'vault_mirror_state')",
        )
        .fetch_one(&mut **tx)
        .await
        .map_err(PersistenceError::from)?;
        if has_baselines {
            sqlx::query(
                "INSERT INTO vault_mirror_state(note_id, last_mirrored_sha256) \
                 SELECT id, ? FROM daily_notes_workspace WHERE true \
                 ON CONFLICT(note_id) DO UPDATE SET \
                     last_mirrored_sha256 = excluded.last_mirrored_sha256",
            )
            .bind(RESTORED_BASELINE)
            .execute(&mut **tx)
            .await
            .map_err(PersistenceError::from)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn every_restored_note_waits_to_be_written_and_older_backups_are_left_alone() {
        let pool = sourcework_runtime::testing::sqlite::migrated_in_memory()
            .await
            .unwrap();
        let db = Database::new(pool.clone());
        for id in ["mirrored", "never-mirrored"] {
            sqlx::query(
                "INSERT INTO daily_notes_workspace (id, title, content, created_at, updated_at) \
                 VALUES (?, 'T', 'text', '2026-11-19T00:00:00Z', '2026-11-19T00:01:00Z')",
            )
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
        }
        sqlx::query("DELETE FROM vault_write_outbox")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO vault_mirror_state(note_id, last_mirrored_sha256) VALUES ('mirrored', 'abc')")
            .execute(&pool)
            .await
            .unwrap();

        queue_all(&db).await.unwrap();

        let queued: Vec<(String, i64, String)> = sqlx::query_as(
            "SELECT o.note_id, o.mirror_complete, m.last_mirrored_sha256 \
             FROM vault_write_outbox o JOIN vault_mirror_state m ON m.note_id = o.note_id \
             ORDER BY o.note_id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            queued,
            ["mirrored", "never-mirrored"].map(|id| (
                id.to_string(),
                0,
                RESTORED_BASELINE.to_string()
            ))
        );

        sqlx::query("DROP TABLE vault_write_outbox")
            .execute(&pool)
            .await
            .unwrap();
        queue_all(&db).await.unwrap();
    }
}
