//! Which cleanups a start runs, in what order, and what each one logs.

use std::fmt::Display;
use std::path::PathBuf;
use std::sync::Arc;

use chrono::Utc;

use super::{
    open_gate_if_owner, reconcile_interrupted_verifications, reconcile_orphaned_attachments,
    reconcile_orphaned_files, reconcile_orphaned_sessions, reconcile_stale_downloads,
    reconcile_stuck_turns, sweep_stale_model_part_files, LibrarySweeps, STALE_MODEL_PART_MAX_AGE,
};
use crate::features::conversation::chat::resumable_research_requests;
use crate::features::download::download_repository::DownloadRepository;
use crate::features::indexing::library_owner::LibraryFiles;
use crate::infrastructure::storage::FileIntents;
use crate::interfaces::di::Container;
use sourcework_core::shared::runtime::background::BackgroundTasks;

/// The cleanups that must be over before anything else may start: deciding
/// whether this database may delete library files, and pausing the downloads
/// the last run left part way, which the download listeners would race.
pub async fn settle_before_workers(container: &Container, downloads: &Arc<dyn DownloadRepository>) {
    // Several cleanups delete files that no row of this database names: model
    // directories, imported files, frozen pages and chat pictures. A leaked
    // file costs disk and a deleted one cannot be recovered, so only the
    // database that owns the files may. A fresh one beside them, after a
    // corrupt database was moved aside or in a second copy of the app, would
    // take every one. Decided once, here: the gate stays shut otherwise, and
    // each cleanup reads it.
    match LibraryFiles::current() {
        Ok(files) => {
            open_gate_if_owner(container.database(), &files, container.sweep_gate()).await;
        }
        Err(error) => {
            tracing::warn!(%error, "Not deleting files that no row of this database names: could not find the library");
        }
    }

    report(
        "unfinished downloads paused",
        reconcile_stale_downloads(Arc::clone(downloads), Utc::now()).await,
    );
}

/// Start every other cleanup in the background.
pub fn start_in_background(
    container: &Container,
    downloads: Arc<dyn DownloadRepository>,
    model_dir: PathBuf,
    background: &BackgroundTasks,
) {
    clean_up_models(container, downloads, model_dir, background);
    settle_conversations(container, background);

    // Files nothing references any more: an import that crashed before it
    // committed, a snapshot or picture whose row is gone. Without this they
    // stay on disk forever and get packed into every backup.
    let jobs = Arc::clone(container.jobs());
    LibrarySweeps {
        library_gc: container.library_gc(),
        snapshots: container.web_page_snapshots(),
        images: container.chat_images_service(),
    }
    .start(container.sweep_gate(), background, async move {
        resumable_research_requests(jobs.store()).await
    });

    delete_orphaned_attachments(container, background);
}

/// One after another: the sessions first, because the part files a session can
/// still continue are kept.
fn clean_up_models(
    container: &Container,
    downloads: Arc<dyn DownloadRepository>,
    model_dir: PathBuf,
    background: &BackgroundTasks,
) {
    let models = Arc::clone(container.core.downloaded_models());
    let gate = Arc::clone(container.sweep_gate());
    background.spawn(async move {
        report(
            "download sessions without a model deleted",
            reconcile_orphaned_sessions(Arc::clone(&downloads), Arc::clone(&models)).await,
        );
        report(
            "model files without a model deleted",
            reconcile_orphaned_files(models, &model_dir, &gate).await,
        );
        report(
            "abandoned model part files deleted",
            sweep_stale_model_part_files(downloads, &model_dir, &gate, STALE_MODEL_PART_MAX_AGE)
                .await,
        );
    });
}

fn settle_conversations(container: &Container, background: &BackgroundTasks) {
    // A question the last run quit under would show as in flight for good;
    // fail it so it can be retried. The question of a research turn stays: its
    // job is delivered again and answers it.
    let database = container.database().clone();
    let jobs = Arc::clone(container.jobs());
    background.spawn(async move {
        report(
            "interrupted conversation turns marked failed",
            reconcile_stuck_turns(&database, jobs.store()).await,
        );
    });

    // A grounding check the last run quit under would show "Checking…" for
    // good; mark it not checked before the first conversation loads.
    let database = container.database().clone();
    background.spawn(async move {
        report(
            "interrupted grounding checks marked not checked",
            reconcile_interrupted_verifications(&database).await,
        );
    });
}

/// Attachments whose conversation was deleted while they could not be. They are
/// owned by a chat that no longer exists, so they are hidden from the library
/// and reachable from no conversation's retrieval; the conversation's delete
/// recorded them, and nothing but this can free them. A conversation row gone
/// without that record orphans nothing.
fn delete_orphaned_attachments(container: &Container, background: &BackgroundTasks) {
    let scope = container.document_scope();
    let documents = container.delete_document_use_case();
    let intents = FileIntents::new(container.database().clone());
    background.spawn(async move {
        let delete = |document_id: String| {
            let documents = Arc::clone(&documents);
            async move { documents.execute(document_id).await.map(|_| ()) }
        };
        match reconcile_orphaned_attachments(scope.as_ref(), &intents, delete).await {
            Ok((0, _)) => {}
            Ok((found, deleted)) => tracing::info!(
                cleanup = "attachments of deleted conversations deleted",
                found,
                deleted,
                "Startup cleanup"
            ),
            Err(error) => tracing::error!(
                cleanup = "attachments of deleted conversations deleted",
                %error,
                "Startup cleanup failed"
            ),
        }
    });
}

/// Log how many rows or files one cleanup settled. One that found nothing to do
/// is not worth a line in every start's log.
fn report<N, E>(cleanup: &'static str, outcome: Result<N, E>)
where
    N: Default + PartialEq + Display,
    E: Display,
{
    match outcome {
        Ok(count) if count == N::default() => {}
        Ok(count) => tracing::info!(cleanup, %count, "Startup cleanup"),
        Err(error) => tracing::error!(cleanup, %error, "Startup cleanup failed"),
    }
}
