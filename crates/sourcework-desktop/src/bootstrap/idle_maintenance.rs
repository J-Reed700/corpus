//! Periodic idle database and disk maintenance.
//!
//! Runs after a startup delay and once a day thereafter, deleting in batched
//! write transactions with a yield between them, then reclaiming free SQLite
//! pages, truncating the WAL and shrinking the page cache.
//!
//! It removes only what the app can rebuild or no longer reads: vectors of
//! superseded embedding models, finished jobs that were only progress, expired
//! caches, old clustering runs, abandoned archive parts and expired Hub
//! uploads. Edit history, recovery copies of the database and anything the
//! user made or decided are never removed here.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use sourcework_core::application::ports::active_models::ActiveModels;
use sourcework_core::domain::sourcing::policy::OWNER_TTL;
use sourcework_core::shared::error::Result;
use sourcework_core::shared::persistence::maintenance::{
    run_incremental_vacuum_slices, shrink_memory,
};
use sourcework_core::shared::persistence::Database;
use sourcework_core::shared::runtime::background::BackgroundTasks;
use sourcework_core::shared::runtime::jobs::JobRuntime;
use tokio::sync::Mutex;
use tokio::time::{Instant, MissedTickBehavior};
use tokio_util::sync::CancellationToken;

use crate::features::backup::archive::sweep_configured_archive_parts;
use sourcework_index::corpus_shape::repository::prune_superseded_runs_batch;
use crate::features::embedding::llama_cpp::EmbeddingServerStarter;
use crate::features::hub::blob_staging::{sweep_expired_staged_blobs, BlobStagingConfig};
use crate::features::hub::pull_sync::HUB_PULL_SYNC_JOB_KIND;
use crate::features::learning::drills::jobs::{DRILL_BUILD, DRILL_GRADING};
use crate::features::learning::practice::coding::jobs::PRACTICE_BUILD;
use crate::features::model_management::cache_adapter::prune_expired_or_superseded_batch;
use crate::features::search::engine::vector_search::runtime_index::RuntimeVectorIndex;
use crate::interfaces::di::modules::saved_vector_space;

/// Nothing waits on maintenance, so it starts once the launch's own database
/// work (migrations, reconciliation, the index load) is over.
const STARTUP_GRACE: Duration = Duration::from_secs(5 * 60);

/// The retention windows below are in days, so a daily pass misses nothing.
const MAINTENANCE_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// Rows per delete transaction. SQLite has one writer, so this bounds how long
/// a save waits behind maintenance; batches repeat until nothing is left.
const MAINTENANCE_BATCH_SIZE: i64 = 500;

/// Job kinds whose finished rows were only progress: what they made is stored
/// elsewhere and nothing reads the row later. Every other kind is kept, since
/// deleting a job cascades to what hangs off it (lesson claim reviews, with the
/// user's verdicts) and some work still to be done is a finished row (a failed
/// Hub memory forward).
const PROGRESS_ONLY_JOB_KINDS: &[&str] = &[
    // The pull sync store holds the sync state and the last error.
    HUB_PULL_SYNC_JOB_KIND,
    // The snapshot row holds its own status and error.
    crate::features::web::snapshots::job::KIND,
    // Drafts are saved as discussions; only live jobs are shown.
    crate::features::git_review::pass::KIND,
    // The built drill is in the drill tables.
    DRILL_BUILD,
    // The grade or the error is on the drill attempt.
    DRILL_GRADING,
    // The built problem is saved as an activity.
    PRACTICE_BUILD,
];

/// Those jobs are read only just after they finish; a month leaves recent ones
/// for diagnosing a failure.
const TERMINAL_JOBS_TTL_DAYS: i64 = 30;

/// Clustering runs are regenerated from the documents and the newest is kept
/// whatever its age; a month of older ones stays for diagnosing a change.
const CLUSTER_RUNS_TTL_DAYS: i64 = 30;

/// The vector space of the embedding model saved as active.
#[async_trait]
pub trait SavedEmbeddingSpace: Send + Sync {
    async fn identity(&self) -> Result<Option<String>>;
}

/// [`SavedEmbeddingSpace`] read from the active model's row and GGUF header.
pub struct ActiveModelSpace {
    pub active_models: Arc<dyn ActiveModels>,
    pub starter: Arc<dyn EmbeddingServerStarter>,
}

#[async_trait]
impl SavedEmbeddingSpace for ActiveModelSpace {
    async fn identity(&self) -> Result<Option<String>> {
        saved_vector_space(self.active_models.as_ref(), self.starter.as_ref()).await
    }
}

/// Dependencies for [`run_maintenance_pass`] and [`spawn_idle_maintenance`].
#[derive(Clone)]
pub struct IdleMaintenanceContext {
    pub database: Database,
    pub data_dir: PathBuf,
    pub jobs: Arc<JobRuntime>,
    pub runtime_index: Arc<RuntimeVectorIndex>,
    /// Held by an embedding model switch while it prepares and saves.
    pub embedding_switch: Arc<Mutex<()>>,
    pub saved_embedding: Arc<dyn SavedEmbeddingSpace>,
}

/// Counts of reclaimed operational rows and files from one maintenance pass.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct MaintenanceReport {
    pub superseded_embeddings: u64,
    pub terminal_jobs: u64,
    pub model_catalog_cache: u64,
    pub sourcing_owner_cache: u64,
    pub superseded_cluster_runs: u64,
    pub stale_archive_parts: usize,
    pub expired_hub_staged_blobs: usize,
    pub vacuum_slices: usize,
}

impl MaintenanceReport {
    fn total_db_rows_pruned(&self) -> u64 {
        self.superseded_embeddings
            .saturating_add(self.terminal_jobs)
            .saturating_add(self.model_catalog_cache)
            .saturating_add(self.sourcing_owner_cache)
            .saturating_add(self.superseded_cluster_runs)
    }
}

/// Repeatedly executes a bounded batch-delete closure until either no rows
/// remain, a short batch signals completion, an error occurs, or shutdown
/// cancels maintenance. Yields between batches so interactive SQLite writers
/// are never starved.
async fn drain_batches<F, Fut, E>(
    cancel: &CancellationToken,
    label: &'static str,
    mut step: F,
) -> u64
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<u64, E>>,
    E: std::fmt::Display,
{
    let batch_limit = u64::try_from(MAINTENANCE_BATCH_SIZE).unwrap_or(500);
    let mut total = 0u64;
    while !cancel.is_cancelled() {
        match step().await {
            Ok(0) => break,
            Ok(deleted) => {
                total = total.saturating_add(deleted);
                if deleted < batch_limit {
                    break;
                }
                tokio::task::yield_now().await;
            }
            Err(error) => {
                tracing::warn!(%error, task = label, "Idle maintenance batch failed; continuing");
                break;
            }
        }
    }
    total
}

/// Run a one-shot sweep of expired `hub_staging` blobs if the directory exists
/// on disk (important when the in-app Memory Hub is disabled so previously
/// staged uploads still expire after their 24h TTL).
pub async fn sweep_hub_staging_if_present(database: &Database, data_dir: &Path) -> usize {
    let config = BlobStagingConfig::for_data_dir(data_dir);
    let exists = tokio::fs::try_exists(&config.staging_dir)
        .await
        .unwrap_or(false);
    if !exists {
        return 0;
    }
    match sweep_expired_staged_blobs(database, &config.staging_dir, config.ttl).await {
        Ok(report) => {
            let total = report.removed_blobs.saturating_add(report.removed_parts);
            if total > 0 {
                tracing::info!(
                    removed_blobs = report.removed_blobs,
                    removed_parts = report.removed_parts,
                    "Swept expired Memory Hub staged blobs"
                );
            }
            total
        }
        Err(error) => {
            tracing::warn!(%error, "Failed to sweep Memory Hub staged blobs");
            0
        }
    }
}

/// Delete one batch of vectors that are not of the model in use. Deletes
/// nothing while a switch is preparing the next model's vectors, or until the
/// index has been rebound to the model saved as active: before that, the
/// vectors the index does not know are the new model's.
async fn prune_superseded_vectors(ctx: &IdleMaintenanceContext) -> Result<u64> {
    // Held over the delete, so a switch cannot start preparing under it.
    let Ok(_switch) = ctx.embedding_switch.try_lock() else {
        return Ok(0);
    };
    let Some(identity) = ctx.runtime_index.identity() else {
        return Ok(0);
    };
    if !ctx.runtime_index.is_ready()
        || ctx.saved_embedding.identity().await?.as_deref() != Some(identity.as_str())
    {
        return Ok(0);
    }
    sourcework_store::embedding::generation::prune_superseded_batch(
        &ctx.database,
        &identity,
        MAINTENANCE_BATCH_SIZE,
    )
    .await
}

/// Execute one complete batched idle maintenance pass.
pub async fn run_maintenance_pass(
    ctx: &IdleMaintenanceContext,
    cancel: &CancellationToken,
) -> MaintenanceReport {
    let mut report = MaintenanceReport::default();

    // 1. Vectors of embedding models other than the one in use.
    if !cancel.is_cancelled() {
        report.superseded_embeddings = drain_batches(cancel, "superseded_embeddings", || {
            prune_superseded_vectors(ctx)
        })
        .await;
    }

    // 2. Old progress-only jobs (cascading their events and checkpoints).
    if !cancel.is_cancelled() {
        let cutoff_ms =
            (Utc::now() - chrono::Duration::days(TERMINAL_JOBS_TTL_DAYS)).timestamp_millis();
        let store = ctx.jobs.store().clone();
        report.terminal_jobs = drain_batches(cancel, "terminal_jobs", move || {
            let store = store.clone();
            async move {
                store
                    .prune_terminal_batch(
                        PROGRESS_ONLY_JOB_KINDS,
                        cutoff_ms,
                        MAINTENANCE_BATCH_SIZE,
                    )
                    .await
            }
        })
        .await;
    }

    // 3. Expired and superseded-version model_catalog_cache rows.
    if !cancel.is_cancelled() {
        let now_secs = Utc::now().timestamp();
        let db = ctx.database.clone();
        report.model_catalog_cache =
            drain_batches(cancel, "model_catalog_cache", move || {
                let db = db.clone();
                async move {
                    prune_expired_or_superseded_batch(&db, now_secs, MAINTENANCE_BATCH_SIZE).await
                }
            })
            .await;
    }

    // 4. Expired sourcing_owner_cache rows past OWNER_TTL.
    if !cancel.is_cancelled() {
        let ttl_secs = i64::try_from(OWNER_TTL.as_secs()).unwrap_or(30 * 24 * 3600);
        let cutoff_secs = Utc::now().timestamp().saturating_sub(ttl_secs);
        let db = ctx.database.clone();
        report.sourcing_owner_cache = drain_batches(cancel, "sourcing_owner_cache", move || {
            let db = db.clone();
            async move {
                sourcework_web::services::sourcing::prune_expired_owner_cache_batch(
                    &db,
                    cutoff_secs,
                    MAINTENANCE_BATCH_SIZE,
                )
                .await
            }
        })
        .await;
    }

    // 5. Superseded cluster_runs older than 30 days (always preserving latest run).
    if !cancel.is_cancelled() {
        let cutoff = Utc::now() - chrono::Duration::days(CLUSTER_RUNS_TTL_DAYS);
        let db = ctx.database.clone();
        report.superseded_cluster_runs =
            drain_batches(cancel, "superseded_cluster_runs", move || {
                let db = db.clone();
                async move { prune_superseded_runs_batch(&db, cutoff, MAINTENANCE_BATCH_SIZE).await }
            })
            .await;
    }

    // 6. Abandoned temporary files.
    if !cancel.is_cancelled() {
        report.stale_archive_parts = sweep_configured_archive_parts(&ctx.data_dir).await;
        report.expired_hub_staged_blobs =
            sweep_hub_staging_if_present(&ctx.database, &ctx.data_dir).await;
    }

    // 7. Free-page reclamation, WAL truncation and memory shrink.
    if !cancel.is_cancelled() {
        match run_incremental_vacuum_slices(&ctx.database, cancel).await {
            Ok(slices) => report.vacuum_slices = slices,
            Err(error) => {
                tracing::warn!(%error, "Incremental vacuum slice failed");
            }
        }
        if report.total_db_rows_pruned() > 0 || report.vacuum_slices > 0 {
            if let Err(error) = ctx.database.wal_checkpoint_truncate().await {
                tracing::warn!(%error, "Idle WAL checkpoint failed");
            }
        }
        if let Err(error) = shrink_memory(&ctx.database).await {
            tracing::debug!(%error, "Idle SQLite shrink_memory failed");
        }
    }

    if report.total_db_rows_pruned() > 0
        || report.stale_archive_parts > 0
        || report.expired_hub_staged_blobs > 0
        || report.vacuum_slices > 0
    {
        tracing::info!(
            superseded_embeddings = report.superseded_embeddings,
            terminal_jobs = report.terminal_jobs,
            model_catalog_cache = report.model_catalog_cache,
            sourcing_owner_cache = report.sourcing_owner_cache,
            superseded_cluster_runs = report.superseded_cluster_runs,
            stale_archive_parts = report.stale_archive_parts,
            expired_hub_staged_blobs = report.expired_hub_staged_blobs,
            vacuum_slices = report.vacuum_slices,
            "Completed idle storage maintenance pass"
        );
    }

    report
}

/// Spawn the startup one-shot `hub_staging` expiry sweep and the daily idle
/// maintenance task under `background`.
pub fn spawn_idle_maintenance(ctx: IdleMaintenanceContext, background: &BackgroundTasks) {
    let cancel = background.token();

    // One-shot startup expiry sweep for `hub_staging` if it exists on disk,
    // ensuring staged uploads still expire even when the in-app Hub is off.
    let hub_db = ctx.database.clone();
    let hub_data_dir = ctx.data_dir.clone();
    let hub_cancel = cancel.clone();
    background.spawn(async move {
        if hub_cancel.is_cancelled() {
            return;
        }
        let _ = sweep_hub_staging_if_present(&hub_db, &hub_data_dir).await;
    });

    // Daily idle maintenance loop delayed by STARTUP_GRACE.
    background.spawn(async move {
        let mut ticker =
            tokio::time::interval_at(Instant::now() + STARTUP_GRACE, MAINTENANCE_INTERVAL);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => break,
                _ = ticker.tick() => {}
            }
            if cancel.is_cancelled() {
                break;
            }
            run_maintenance_pass(&ctx, &cancel).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::vector_index::{USearchVectorIndex, VectorIndexCompression};
    use sourcework_core::shared::persistence::embedding_encoding::encode_embedding;
    use sourcework_core::shared::runtime::jobs::NewJob;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

    struct Saved(&'static str);

    #[async_trait]
    impl SavedEmbeddingSpace for Saved {
        async fn identity(&self) -> Result<Option<String>> {
            Ok(Some(self.0.to_owned()))
        }
    }

    #[tokio::test]
    async fn maintenance_pass_prunes_operational_tables_and_reclaims_space() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("sourcework.db");
        let opts = SqliteConnectOptions::new()
            .filename(&db_path)
            .create_if_missing(true)
            .pragma("journal_mode", "WAL")
            .pragma("foreign_keys", "ON")
            .pragma("auto_vacuum", "INCREMENTAL")
            .pragma("journal_size_limit", "67108864");
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await
            .unwrap();
        let db = Database::new(pool.clone());
        crate::infrastructure::persistence::database::run_migrations(&db)
            .await
            .unwrap();

        // Initialize model_catalog_cache schema via repository helper.
        let mock_catalog =
            Arc::new(sourcework_core::application::ports::MockModelCatalogPort::new());
        let _cache = crate::features::model_management::cache_adapter::ModelCacheAdapter::new(
            db.clone(),
            mock_catalog,
        )
        .await
        .unwrap();

        // Seed 1 document + 1 chunk + active & superseded embedding generation vectors.
        sqlx::query(
            "INSERT INTO documents (id, file_path, file_name, size_bytes, modified_at, checksum) \
             VALUES ('doc-1', '/tmp/a.txt', 'a.txt', 10, '2026-01-01', 'chk-1')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO text_chunks (id, document_id, chunk_index, content, token_count, start_char, end_char) \
             VALUES ('chunk-1', 'doc-1', 0, 'hello', 1, 0, 5)",
        )
        .execute(&pool)
        .await
        .unwrap();
        let vec_blob = encode_embedding(&[1.0_f32, 0.0, 0.0, 0.0]);
        for identity in ["old-model:v1", "active-model:v2"] {
            sqlx::query(
                "INSERT INTO embedding_generation_vectors (model_identity, chunk_id, content_hash, embedding, dimension) \
                 VALUES (?, 'chunk-1', 'h', ?, 4)",
            )
            .bind(identity)
            .bind(&vec_blob)
            .execute(&pool)
            .await
            .unwrap();
        }

        // Seed an old completed job of a progress-only kind and of a kept one.
        let jobs = JobRuntime::new(db.clone());
        for (kind, operation) in [(HUB_PULL_SYNC_JOB_KIND, "op-old"), ("test.kept", "op-kept")] {
            let old_job = jobs
                .store()
                .submit(&NewJob {
                    kind: kind.into(),
                    subject_id: None,
                    operation_id: operation.into(),
                    payload_hash: "h".into(),
                    requested: serde_json::json!({}),
                    progress_total: 1,
                    message: "Queued".into(),
                })
                .await
                .unwrap()
                .id;
            let _ = jobs.store().claim(&old_job).await.unwrap().unwrap();
            jobs.store().complete(&old_job, "ok", "Done").await.unwrap();
        }
        sqlx::query("UPDATE jobs SET finished_at = 1000, created_at = 500")
            .execute(&pool)
            .await
            .unwrap();

        // Seed an expired model_catalog_cache row and an expired sourcing_owner_cache row.
        sqlx::query(
            "INSERT INTO model_catalog_cache (query, results_json, cached_at, expires_at) \
             VALUES ('v1:old:10', '[]', 100, 200)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO sourcing_owner_cache (cache_key, subject_name, subject_kind, origins_json, resolved_by, updated_at) \
             VALUES ('old-owner', 'acme', 'org', '[]', 'wikidata', 100)",
        )
        .execute(&pool)
        .await
        .unwrap();

        // Seed 2 cluster runs (both old -> newest survives, oldest pruned).
        for (id, ran_at) in [
            ("run-old", "2020-01-01T00:00:00+00:00"),
            ("run-latest", "2020-02-01T00:00:00+00:00"),
        ] {
            sqlx::query(
                "INSERT INTO cluster_runs (id, ran_at, doc_count, cluster_count, noise_count, params_hash, duration_ms, llm_calls) \
                 VALUES (?, ?, 1, 0, 0, 'h', 1, 0)",
            )
            .bind(id)
            .bind(ran_at)
            .execute(&pool)
            .await
            .unwrap();
        }

        // Build a ready RuntimeVectorIndex bound to `active-model:v2`.
        let background = Arc::new(BackgroundTasks::default());
        let index = Arc::new(USearchVectorIndex::new(4, None).unwrap());
        let runtime_index = Arc::new(RuntimeVectorIndex::new(
            index,
            Some("active-model:v2".to_string()),
            dir.path().join("usearch-active.usearch"),
            VectorIndexCompression::None,
            None,
            db.clone(),
            Arc::clone(&background),
        ));

        let ctx = IdleMaintenanceContext {
            database: db.clone(),
            data_dir: dir.path().to_path_buf(),
            jobs,
            runtime_index,
            embedding_switch: Arc::default(),
            saved_embedding: Arc::new(Saved("active-model:v2")),
        };

        // A switch in flight, or an index not yet rebound to the saved model,
        // keeps every vector.
        let preparing = Arc::clone(&ctx.embedding_switch).lock_owned().await;
        assert_eq!(prune_superseded_vectors(&ctx).await.unwrap(), 0);
        drop(preparing);
        let behind = IdleMaintenanceContext {
            saved_embedding: Arc::new(Saved("new-model:v3")),
            ..ctx.clone()
        };
        assert_eq!(prune_superseded_vectors(&behind).await.unwrap(), 0);

        let cancel = CancellationToken::new();
        let report = run_maintenance_pass(&ctx, &cancel).await;

        assert_eq!(report.superseded_embeddings, 1);
        assert_eq!(report.terminal_jobs, 1);
        assert_eq!(report.model_catalog_cache, 1);
        assert_eq!(report.sourcing_owner_cache, 1);
        assert_eq!(report.superseded_cluster_runs, 1);

        // The active generation's vector, the kept job and the latest cluster
        // run survive.
        let remaining_jobs: Vec<String> = sqlx::query_scalar("SELECT kind FROM jobs")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(remaining_jobs, vec!["test.kept"]);

        let remaining_identities: Vec<String> =
            sqlx::query_scalar("SELECT model_identity FROM embedding_generation_vectors")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(remaining_identities, vec!["active-model:v2"]);

        let remaining_runs: Vec<String> = sqlx::query_scalar("SELECT id FROM cluster_runs")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(remaining_runs, vec!["run-latest"]);

        db.close().await;
    }
}
