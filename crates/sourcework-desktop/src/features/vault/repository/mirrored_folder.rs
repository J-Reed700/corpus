//! Which folder the notes are mirrored into, so that changing it is never read
//! as every note having been deleted.
use sourcework_core::shared::error::Result;
use sourcework_runtime::persistence::{Database, PersistenceError, ReadTx};
use std::path::Path;

/// The row of `vault_mirror_state` naming the folder the notes are mirrored
/// into. No note can have this id: `safe_note_id` refuses an empty one.
const FOLDER_ROW: &str = "";

async fn mirrored_folder(tx: &mut ReadTx) -> Result<Option<String>> {
    Ok(
        sqlx::query_scalar("SELECT last_mirrored_sha256 FROM vault_mirror_state WHERE note_id = ?")
            .bind(FOLDER_ROW)
            .fetch_optional(&mut **tx)
            .await
            .map_err(PersistenceError::from)?,
    )
}

/// Whether the notes are mirrored into `root`, so that a note without a file
/// there can mean its file was deleted.
pub(in crate::features::vault) async fn mirrors_into(db: &Database, root: &Path) -> Result<bool> {
    let mut read = db.begin_read().await?;
    let folder = mirrored_folder(&mut read).await?;
    read.commit().await?;
    Ok(folder.is_some_and(|folder| Path::new(&folder) == root))
}

/// Mirror the notes into `root` from now on. When they were mirrored into
/// another folder, every note is queued to be written to this one in the same
/// transaction, so none is taken for a note whose file was deleted here. The
/// first folder seen is where the notes already are.
///
/// `root` is the folder as the settings name it, never its resolved path: two
/// spellings of one folder would read as a change each time they alternate.
pub(in crate::features::vault) async fn follow_folder(db: &Database, root: &Path) -> Result<()> {
    if mirrors_into(db, root).await? {
        return Ok(());
    }
    let mut tx = db.begin_write().await?;
    let known: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM vault_mirror_state WHERE note_id = ?)")
            .bind(FOLDER_ROW)
            .fetch_one(&mut *tx)
            .await
            .map_err(PersistenceError::from)?;
    if known {
        tracing::info!(root = %root.display(), "Vault folder changed; writing every note to it");
        sourcework_store::restored_notes::queue_all_in_tx(&mut tx).await?;
    }
    sqlx::query(
        "INSERT INTO vault_mirror_state (note_id, last_mirrored_sha256) VALUES (?, ?) \
         ON CONFLICT(note_id) DO UPDATE SET last_mirrored_sha256 = excluded.last_mirrored_sha256",
    )
    .bind(FOLDER_ROW)
    .bind(root.to_string_lossy())
    .execute(&mut *tx)
    .await
    .map_err(PersistenceError::from)?;
    tx.commit().await?;
    Ok(())
}
