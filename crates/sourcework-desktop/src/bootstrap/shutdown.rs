//! What Sourcework does when it quits, or could not start.

use super::background_workers::BackgroundWorkers;
use crate::features::hub::runtime_host::{HubHostController, EXIT_DRAIN};
use crate::features::llm::engine::sidecar_manager::SidecarRegistry;
use crate::infrastructure::observability::tracing::shutdown_tracing;
use crate::interfaces::di::Container;
use sourcework_core::shared::error::Result;
use sourcework_core::shared::runtime::background::BackgroundTasks;
use sourcework_runtime::jobs::JobRuntime;
use sourcework_runtime::persistence::Database;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tokio_util::sync::CancellationToken;

// global-state: process-wide idempotency guard so macOS WindowEvent::Destroyed
// followed by ExitRequested never runs graceful_shutdown twice.
static SHUTDOWN_STARTED: AtomicBool = AtomicBool::new(false);

/// Bounded wait to empty the write-ahead log. Without it the log stays on disk
/// until the next launch, and nothing is lost.
const WAL_TRUNCATE_TIMEOUT: Duration = Duration::from_secs(2);
/// Extended timeout for connections still busy with a statement.
const DB_CLOSE_TIMEOUT: Duration = Duration::from_secs(10);
/// Bounded wait for `BackgroundTasks` workers to finish critical writes.
const TASKS_WAIT_TIMEOUT: Duration = Duration::from_secs(4);
/// How long running jobs get to reach their cancellation points before
/// remaining running jobs are suspended in bulk.
const JOBS_DRAIN_TIMEOUT: Duration = Duration::from_secs(5);
/// Bounded wait for suspending any jobs still marked running after drain.
const SUSPEND_RUNNING_TIMEOUT: Duration = Duration::from_secs(2);
/// Bounded wait for `BackgroundWorkers::stop` (which uses an internal 3s
/// cooperative grace period before aborting unresponsive workers).
const WORKERS_STOP_TIMEOUT: Duration = Duration::from_secs(4);
/// Bounded wait for `llama-server` sidecars to finish `SIGTERM` cleanup and
/// reap (`GRACEFUL_KILL_TIMEOUT = 2s` plus reap headroom).
const SIDECAR_SHUTDOWN_TIMEOUT: Duration = Duration::from_millis(2_500);
/// Bounded wait for the in-app Memory Hub host: `EXIT_DRAIN` (1s) for requests
/// in flight plus headroom to close its listener.
const HUB_STOP_TIMEOUT: Duration = Duration::from_secs(2);
/// Bounded wait for each of the summary, folder and course index closes. They
/// run concurrently, alongside the vector flush, which has no limit of its own
/// (see `flush_vector_index`).
const INDEX_CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
/// Outer bound on everything before the database closes, so that
/// `database.close()` always receives its dedicated final `DB_CLOSE_TIMEOUT`.
/// Stopping the Hub, sidecars, tasks, jobs and workers, all at once, takes at
/// most max(2s, 2.5s, 4s, 5s + 2s, 4s) = 7s, which leaves the indexes at least
/// 5s. The summary, folder and course closes are each held to 2s; the vector
/// flush runs until this bound.
const PRE_DB_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(12);
/// Process-wide hard safety net strictly greater than
/// `PRE_DB_SHUTDOWN_TIMEOUT + WAL_TRUNCATE_TIMEOUT + DB_CLOSE_TIMEOUT`
/// (12s + 2s + 10s = 24s), so earlier steps never starve `database.close()`.
const TOTAL_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(25);

/// Stops everything Sourcework is running and closes its library, when it quits or
/// could not start. Runs once: any later call returns at once.
pub fn graceful_shutdown(app: &AppHandle) {
    if SHUTDOWN_STARTED.swap(true, Ordering::AcqRel) {
        tracing::debug!(
            "Graceful shutdown already completed or in progress; skipping duplicate call"
        );
        return;
    }
    let started = Instant::now();
    tracing::info!("Exit requested, starting graceful shutdown");
    refuse_new_work(app);

    tauri::async_runtime::block_on(async {
        let in_time = tokio::time::timeout(TOTAL_SHUTDOWN_TIMEOUT, shut_down(app))
            .await
            .is_ok();
        if in_time {
            tracing::info!(
                duration_ms = started.elapsed().as_millis(),
                "Graceful shutdown completed successfully"
            );
        } else {
            tracing::error!(
                timeout_secs = TOTAL_SHUTDOWN_TIMEOUT.as_secs(),
                "Graceful shutdown timed out, forcing exit"
            );
        }
        // Writes out the OTEL spans and log lines still in memory, also before a
        // forced exit.
        shutdown_tracing();
        if !in_time {
            std::process::exit(0);
        }
    });
}

/// Closes the ways to start work and tells what is running to stop, so that the
/// waits that follow end.
fn refuse_new_work(app: &AppHandle) {
    if let Some(tasks) = app.try_state::<Arc<BackgroundTasks>>() {
        tasks.close();
    }
    if let Some(container) = app.try_state::<Container>() {
        container.jobs().close();
    }
    if let Some(cancel) = app.try_state::<CancellationToken>() {
        cancel.cancel();
    }
}

/// The order of a shutdown: what writes stops, the indexes are saved, and the
/// database, which both need, closes last.
async fn shut_down(app: &AppHandle) {
    let tasks = app.try_state::<Arc<BackgroundTasks>>();
    let container = app.try_state::<Container>();
    let before_database = async {
        // At the same time, so that a model server can finish its cleanup while
        // the work that used it settles.
        tokio::join!(
            stop_hub(app),
            stop_sidecars(app),
            async {
                if let Some(tasks) = &tasks {
                    wait_for_tasks(tasks).await;
                }
            },
            async {
                if let Some(container) = &container {
                    stop_jobs(container.jobs()).await;
                }
            },
            stop_workers(app)
        );
        if let Some(container) = &container {
            save_indexes(container).await;
        }
    };
    if tokio::time::timeout(PRE_DB_SHUTDOWN_TIMEOUT, before_database)
        .await
        .is_err()
    {
        tracing::error!(
            timeout_secs = PRE_DB_SHUTDOWN_TIMEOUT.as_secs(),
            "Pre-database shutdown phases exceeded budget; proceeding to close database"
        );
    }

    if let Some(container) = &container {
        close_database(container.database()).await;
    } else {
        tracing::warn!("Container not available during shutdown");
    }
}

/// Ends the work of a `container` that has no window, and saves its indexes.
/// The caller has closed its tasks and jobs, and closes the database after.
///
/// Jobs still running are left as they are: the library may hold jobs of kinds
/// only the app registers, which its next launch settles.
pub(super) async fn settle_headless(container: &Container) {
    tokio::join!(
        wait_for_tasks(container.core.background()),
        wait_for_jobs(container.jobs())
    );
    save_indexes(container).await;
}

/// What `work` returns, or `None` when `limit` passes first. The shutdown goes on
/// without it then, and the log names the step: the desktop tests look there for
/// "Database close timed out".
async fn within<T>(limit: Duration, step: &str, work: impl Future<Output = T>) -> Option<T> {
    let done = tokio::time::timeout(limit, work).await.ok();
    if done.is_none() {
        tracing::warn!(timeout_secs = limit.as_secs(), "{step} timed out");
    }
    done
}

async fn stop_hub(app: &AppHandle) {
    if let Some(hub) = app.try_state::<HubHostController>() {
        within(
            HUB_STOP_TIMEOUT,
            "Memory Hub host stop",
            hub.stop(EXIT_DRAIN),
        )
        .await;
    }
}

async fn stop_sidecars(app: &AppHandle) {
    if let Some(registry) = app.try_state::<Arc<SidecarRegistry>>() {
        let count = registry.kill_all_and_wait(SIDECAR_SHUTDOWN_TIMEOUT).await;
        if count > 0 {
            tracing::info!(count, "Stopped the llama-server sidecars");
        }
    }
}

async fn wait_for_tasks(tasks: &BackgroundTasks) {
    within(
        TASKS_WAIT_TIMEOUT,
        "Waiting for background tasks",
        tasks.wait(),
    )
    .await;
}

async fn wait_for_jobs(jobs: &JobRuntime) {
    within(JOBS_DRAIN_TIMEOUT, "Waiting for running jobs", jobs.drain()).await;
}

/// Running jobs reach their cancellation points and are saved as pending or
/// interrupted. What still runs after that is suspended in bulk, so the next
/// launch does not take an orderly exit for a crash.
async fn stop_jobs(jobs: &JobRuntime) {
    wait_for_jobs(jobs).await;
    let suspended = within(
        SUSPEND_RUNNING_TIMEOUT,
        "Suspending the jobs still running",
        jobs.suspend_running(),
    )
    .await;
    match suspended {
        None | Some(Ok(0)) => {}
        Some(Ok(count)) => tracing::info!(count, "Suspended jobs still running at exit"),
        Some(Err(error)) => tracing::error!(%error, "Could not suspend the jobs still running"),
    }
}

async fn stop_workers(app: &AppHandle) {
    let cancel = app.try_state::<CancellationToken>();
    let workers = app.try_state::<BackgroundWorkers>();
    if let (Some(cancel), Some(workers)) = (cancel, workers) {
        within(
            WORKERS_STOP_TIMEOUT,
            "Background workers stop",
            workers.stop(&cancel),
        )
        .await;
    }
}

/// Saves every search index at the same time. The database is still open: the
/// vector index's manifest holds row counts from it, which decide whether the
/// next launch can trust that index or rebuilds it from SQLite.
async fn save_indexes(container: &Container) {
    let vectors = async {
        if let Some(persistence) = container.search.index_persistence() {
            flush_vector_index(persistence.flush_if_dirty()).await;
        }
    };
    tokio::join!(
        vectors,
        flush_summary_index(container),
        close_folder_index(container),
        close_course_indexes(container)
    );
}

/// Run the vector index flush with no limit of its own. The save removes the
/// manifest before it writes, and the manifest is written again only after the
/// save returns, in this same future. Dropping it part way leaves no manifest,
/// so the next launch rebuilds the index from SQLite, and an index large enough
/// to miss a short limit would miss it on every quit.
/// `PRE_DB_SHUTDOWN_TIMEOUT` bounds it.
async fn flush_vector_index(flush: impl Future<Output = Result<bool>>) {
    match flush.await {
        Ok(true) => tracing::info!("Vector index flushed before shutdown"),
        Ok(false) => {}
        Err(error) => tracing::warn!(
            %error,
            "Could not flush the vector index; it will be rebuilt on next launch"
        ),
    }
}

async fn flush_summary_index(container: &Container) {
    let flushed = within(
        INDEX_CLOSE_TIMEOUT,
        "Summary vector index flush",
        container.summary_tier().flush_all(),
    )
    .await;
    match flushed {
        None | Some(Ok(0)) => {}
        Some(Ok(count)) => {
            tracing::info!(count, "Summary vector indexes flushed before shutdown");
        }
        Some(Err(error)) => tracing::warn!(
            %error,
            "Could not flush the summary vector index before shutdown"
        ),
    }
}

async fn close_folder_index(container: &Container) {
    if let Some(index) = container.folder_index() {
        within(
            INDEX_CLOSE_TIMEOUT,
            "Folder index shutdown",
            index.shutdown(),
        )
        .await;
    }
}

async fn close_course_indexes(container: &Container) {
    if let Some(indexes) = container.course_indexes() {
        within(
            INDEX_CLOSE_TIMEOUT,
            "Course index shutdown",
            indexes.close_all(),
        )
        .await;
    }
}

/// Empties the write-ahead log, so what this session wrote does not stay on disk
/// twice until the next launch, then closes every connection. One still in use
/// when the limit passes closes with the process.
async fn close_database(database: &Database) {
    tracing::info!(
        connections = database.open_connections(),
        "Closing database connections"
    );
    let checkpoint = within(
        WAL_TRUNCATE_TIMEOUT,
        "WAL truncate checkpoint",
        database.wal_checkpoint_truncate(),
    )
    .await;
    match checkpoint {
        None => {}
        Some(Ok((busy, log, checkpointed))) => tracing::debug!(
            busy,
            log,
            checkpointed,
            "WAL checkpointed and truncated before shutdown"
        ),
        Some(Err(error)) => tracing::debug!(
            %error,
            "WAL truncate checkpoint skipped during shutdown"
        ),
    }
    if within(DB_CLOSE_TIMEOUT, "Database close", database.close())
        .await
        .is_some()
    {
        tracing::info!("Database connections closed successfully");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_vector_flush_slower_than_the_other_index_closes_runs_to_completion() {
        let finished = AtomicBool::new(false);
        flush_vector_index(async {
            tokio::time::sleep(INDEX_CLOSE_TIMEOUT * 2).await;
            finished.store(true, Ordering::SeqCst);
            Ok(true)
        })
        .await;
        assert!(finished.load(Ordering::SeqCst));
    }

    #[test]
    fn shutdown_timeout_budget_never_starves_database_close() {
        let phase1_worst_case = TASKS_WAIT_TIMEOUT
            .max(JOBS_DRAIN_TIMEOUT + SUSPEND_RUNNING_TIMEOUT)
            .max(WORKERS_STOP_TIMEOUT)
            .max(SIDECAR_SHUTDOWN_TIMEOUT)
            .max(HUB_STOP_TIMEOUT);
        let phase2_worst_case = INDEX_CLOSE_TIMEOUT;

        assert!(
            PRE_DB_SHUTDOWN_TIMEOUT > phase1_worst_case + phase2_worst_case,
            "PRE_DB_SHUTDOWN_TIMEOUT ({PRE_DB_SHUTDOWN_TIMEOUT:?}) must exceed bounded pre-DB phases ({:?})",
            phase1_worst_case + phase2_worst_case
        );
        assert!(
            TOTAL_SHUTDOWN_TIMEOUT
                > PRE_DB_SHUTDOWN_TIMEOUT + WAL_TRUNCATE_TIMEOUT + DB_CLOSE_TIMEOUT,
            "TOTAL_SHUTDOWN_TIMEOUT ({TOTAL_SHUTDOWN_TIMEOUT:?}) must exceed the time before the database closes and the closing ({:?})",
            PRE_DB_SHUTDOWN_TIMEOUT + WAL_TRUNCATE_TIMEOUT + DB_CLOSE_TIMEOUT
        );
    }
}
