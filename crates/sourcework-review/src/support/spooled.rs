//! Saving a new review or a round whose kept versions overflowed memory
//! (`sources::spool`).
//!
//! The spooled versions are committed batch by batch, each in its own short
//! write transaction, before the one that saves the round naming them, so no
//! hold of the write lock grows with the folder. When a later step fails, the
//! versions already written are taken out again.
//!
//! `GitReviewService::spooled_write` is held across all of it. Two such saves
//! must not interleave, or one discarding its versions could take the other's.
//! It also tells a new review still being written, which has no round yet,
//! from one a crash left behind. Nothing waits for it while holding the
//! database write lock.

use crate::kept::Keep;
use crate::repository::{self, ReviewRecord, SnapshotAppend, SnapshotRecord};
use crate::service::GitReviewService;
use crate::sources::BlobSpoolFile;
use sourcework_core::domain::git_review::FileChange;
use sourcework_core::shared::Result;

impl GitReviewService {
    /// Saves a review with its first round, that round's files and every
    /// version it keeps. The review is listed only once its round is saved,
    /// and all of it is removed if any step fails.
    pub(crate) async fn save_new_review(
        &self,
        review: &ReviewRecord,
        snapshot: &SnapshotRecord,
        files: &[FileChange],
        keep: &Keep<'_>,
        spool: Option<BlobSpoolFile>,
    ) -> Result<()> {
        let db = &self.database;
        let Some(spool) = spool else {
            // Free only while no spooled save is running.
            if let Ok(_idle) = self.spooled_write.try_lock() {
                repository::remove_unfinished_reviews(db).await?;
            }
            return repository::create_review(db, review, snapshot, files, keep).await;
        };

        let _writing = self.spooled_write.lock().await;
        repository::remove_unfinished_reviews(db).await?;
        repository::create_unlisted_review(db, review).await?;
        let saved: Result<()> = async {
            spool
                .flush_to_database(db, &review.id, review.created_at, &mut Vec::new())
                .await?;
            repository::save_first_round(db, review, snapshot, files, keep).await
        }
        .await;
        if saved.is_err() {
            if let Err(error) = repository::delete_review(db, &review.id).await {
                tracing::warn!(%error, "Could not remove a review that was not fully saved");
            }
        }
        saved
    }

    /// Appends a round. One with spooled versions is refused before anything
    /// is written when it is stale, and checked for conflicts again as it is
    /// saved; if that is refused or fails, the versions written for it that no
    /// saved round names are discarded.
    pub(crate) async fn save_round(
        &self,
        append: &SnapshotAppend<'_>,
        spool: Option<BlobSpoolFile>,
    ) -> Result<()> {
        let db = &self.database;
        let Some(spool) = spool else {
            return repository::append_snapshot(db, append).await;
        };

        let _writing = self.spooled_write.lock().await;
        repository::ensure_appendable(db, append).await?;
        let mut written = Vec::new();
        let saved: Result<()> = async {
            spool
                .flush_to_database(db, append.review, append.now, &mut written)
                .await?;
            repository::append_snapshot(db, append).await
        }
        .await;
        if saved.is_err() {
            if let Err(error) = repository::discard_unsaved(db, append.review, &written).await {
                tracing::warn!(%error, "Could not discard the versions of a round that was not saved");
            }
        }
        saved
    }
}
