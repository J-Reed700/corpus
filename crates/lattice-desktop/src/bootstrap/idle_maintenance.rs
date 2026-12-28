//! Periodic idle batched database & disk maintenance.
//!
//! Runs after a startup grace window and once per day thereafter (never on the
//! launch critical path), reclaiming operational/cache/superseded artifacts in
//! bounded write batches with turn-yielding between batches, followed by
//! incremental SQLite freelist reclamation, WAL truncation, and page-cache
//! shrinking.
//!
//! Never imposes arbitrary caps on user data: only TTL-expired operational
//! records, expired caches, superseded embedding/clustering generations, and
//! stale temporary/recovery files are removed.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use lattice_core::domain::sourcing::policy::OWNER_TTL;
use lattice_core::shared::edits::prune_settled_batch;
use lattice_core::shared::persistence::maintenance::{
    ensure_incremental_auto_vacuum, run_incremental_vacuum_slices, shrink_memory,
    DEFAULT_MIN_VACUUM_FREELIST_PAGES, DEFAULT_VACUUM_FREELIST_RATIO,
};
use lattice_core::shared::persistence::Database;
use lattice_core::shared::runtime::background::BackgroundTasks;
use lattice_core::shared::runtime::jobs::JobRuntime;
use tokio::time::{Instant, MissedTickBehavior};
use tokio_util::sync::CancellationToken;

use crate::features::backup::adapter::{
    sweep_stale_recovery_db_copies, CORRUPTED_DB_BAK_MAX_AGE, PRE_RESTORE_MAX_AGE,
};
use crate::features::backup::archive::sweep_configured_archive_parts;
use crate::features::corpus_shape::repository::prune_superseded_runs_batch;
use crate::features::hub::blob_staging::{sweep_expired_staged_blobs, BlobStagingConfig};
use crate::features::model_management::cache_adapter::prune_expired_or_superseded_batch;
use crate::features::search::engine::vector_search::runtime_index::RuntimeVectorIndex;

/// Wait after cold launch before running the first maintenance pass so
/// startup I/O and interactive launch responsiveness stay untouched.
const STARTUP_GRACE: Duration = Duration::from_secs(5 * 60);

/// Run idle maintenance once per day.
const MAINTENANCE_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// Rows deleted per SQLite write transaction before yielding to interactive
/// writers.
const MAINTENANCE_BATCH_SIZE: i64 = 500;

/// Retention window for terminal `jobs` rows (and cascaded events/checkpoints).
const TERMINAL_JOBS_TTL_DAYS: i64 = 30;

/// Retention window for superseded `cluster_runs` (the latest run is always
/// preserved regardless of age).
const CLUSTER_RUNS_TTL_DAYS: i64 = 30;

/// Retention window for settled, superseded `content_edits` history (each
/// entity's latest edit and any active revert chains are always preserved).
const CONTENT_EDITS_TTL_DAYS: i64 = 90;

/// Bounded `PRAGMA incremental_vacuum(256)` slices (~1 MiB each) per daily
/// maintenance pass.
const MAX_INCREMENTAL_VACUUM_SLICES: usize = 16;

/// Dependencies for [`run_maintenance_pass`] and [`spawn_idle_maintenance`].
#[derive(Clone)]
pub struct IdleMaintenanceContext {
    pub database: Database,
    pub data_dir: PathBuf,
    pub jobs: Arc<JobRuntime>,
    pub runtime_index: Arc<RuntimeVectorIndex>,
}

/// Counts of reclaimed operational rows and files from one maintenance pass.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct MaintenanceReport {
    pub superseded_embeddings: u64,
    pub terminal_jobs: u64,
    pub model_catalog_cache: u64,
    pub sourcing_owner_cache: u64,
    pub superseded_cluster_runs: u64,
    pub settled_content_edits: u64,
    pub stale_archive_parts: usize,
    pub stale_recovery_db_copies: usize,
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
            .saturating_add(self.settled_content_edits)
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

/// Execute one complete batched idle maintenance pass.
pub async fn run_maintenance_pass(
    ctx: &IdleMaintenanceContext,
    cancel: &CancellationToken,
) -> MaintenanceReport {
    let mut report = MaintenanceReport::default();

    // 1. Superseded embedding generation vectors once the active index is verified ready.
    if !cancel.is_cancelled() && ctx.runtime_index.is_ready() {
        if let Some(active_identity) = ctx.runtime_index.identity() {
            let db = ctx.database.clone();
            report.superseded_embeddings =
                drain_batches(cancel, "superseded_embeddings", move || {
                    let db = db.clone();
                    let identity = active_identity.clone();
                    async move {
                        lattice_store::embedding::generation::prune_superseded_batch(
                            &db,
                            &identity,
                            MAINTENANCE_BATCH_SIZE,
                        )
                        .await
                    }
                })
                .await;
        }
    }

    // 2. Terminal jobs older than 30 days (cascading job_events/checkpoints/batch items).
    if !cancel.is_cancelled() {
        let cutoff_ms =
            (Utc::now() - chrono::Duration::days(TERMINAL_JOBS_TTL_DAYS)).timestamp_millis();
        let store = ctx.jobs.store().clone();
        report.terminal_jobs = drain_batches(cancel, "terminal_jobs", move || {
            let store = store.clone();
            async move {
                store
                    .prune_terminal_batch(cutoff_ms, MAINTENANCE_BATCH_SIZE)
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
                lattice_web::services::sourcing::prune_expired_owner_cache_batch(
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

    // 6. Settled superseded content_edits older than 90 days (preserving latest + revert chains).
    if !cancel.is_cancelled() {
        let cutoff_ms =
            (Utc::now() - chrono::Duration::days(CONTENT_EDITS_TTL_DAYS)).timestamp_millis();
        let db = ctx.database.clone();
        report.settled_content_edits = drain_batches(cancel, "settled_content_edits", move || {
            let db = db.clone();
            async move { prune_settled_batch(&db, cutoff_ms, MAINTENANCE_BATCH_SIZE).await }
        })
        .await;
    }

    // 7. Disk/temp/recovery artifact GC.
    if !cancel.is_cancelled() {
        let db_path = ctx.data_dir.join("lattice.db");
        report.stale_archive_parts = sweep_configured_archive_parts(&ctx.data_dir).await;
        report.stale_recovery_db_copies =
            sweep_stale_recovery_db_copies(&db_path, PRE_RESTORE_MAX_AGE, CORRUPTED_DB_BAK_MAX_AGE)
                .await;
        report.expired_hub_staged_blobs =
            sweep_hub_staging_if_present(&ctx.database, &ctx.data_dir).await;
    }

    // 8. Incremental SQLite space reclamation, WAL truncation, and memory shrink.
    if !cancel.is_cancelled() {
        if let Err(error) = ensure_incremental_auto_vacuum(
            &ctx.database,
            DEFAULT_VACUUM_FREELIST_RATIO,
            DEFAULT_MIN_VACUUM_FREELIST_PAGES,
        )
        .await
        {
            tracing::warn!(%error, "Failed to ensure incremental auto_vacuum");
        }
        match run_incremental_vacuum_slices(&ctx.database, MAX_INCREMENTAL_VACUUM_SLICES).await {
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
        || report.stale_recovery_db_copies > 0
        || report.expired_hub_staged_blobs > 0
        || report.vacuum_slices > 0
    {
        tracing::info!(
            superseded_embeddings = report.superseded_embeddings,
            terminal_jobs = report.terminal_jobs,
            model_catalog_cache = report.model_catalog_cache,
            sourcing_owner_cache = report.sourcing_owner_cache,
            superseded_cluster_runs = report.superseded_cluster_runs,
            settled_content_edits = report.settled_content_edits,
            stale_archive_parts = report.stale_archive_parts,
            stale_recovery_db_copies = report.stale_recovery_db_copies,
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
    use lattice_core::shared::persistence::embedding_encoding::encode_embedding;
    use lattice_core::shared::runtime::jobs::NewJob;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

    #[tokio::test]
    async fn maintenance_pass_prunes_operational_tables_and_reclaims_space() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("lattice.db");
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
        let mock_catalog = Arc::new(lattice_core::application::ports::MockModelCatalogPort::new());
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

        // Seed an old completed job.
        let jobs = JobRuntime::new(db.clone());
        let old_job = jobs
            .store()
            .submit(&NewJob {
                kind: "test.maint".into(),
                subject_id: None,
                operation_id: "op-old".into(),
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
        sqlx::query("UPDATE jobs SET finished_at = 1000, created_at = 500 WHERE id = ?")
            .bind(&old_job)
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

        // Seed 2 settled content_edits for one entity (seq 1 pruned, seq 2 latest kept).
        for (id, seq, ts) in [("edit-1", 1_i64, 100_i64), ("edit-2", 2_i64, 200_i64)] {
            sqlx::query(
                "INSERT INTO content_edits (id, kind, content_key, scope_feature, scope_container, seq, \
                 origin_json, target_json, ops_json, inverse_json, before_revision, after_revision, \
                 reverts_edit_id, request_sha256, outcome_json, app_version, created_at) \
                 VALUES (?, 'lesson', 'k1', 'learning', 'c1', ?, '\"user\"', NULL, '[]', '[]', 'r1', 'r2', NULL, 'sha', '{}', '1.0', ?)",
            )
            .bind(id)
            .bind(seq)
            .bind(ts)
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
        };
        let cancel = CancellationToken::new();
        let report = run_maintenance_pass(&ctx, &cancel).await;

        assert_eq!(report.superseded_embeddings, 1);
        assert_eq!(report.terminal_jobs, 1);
        assert_eq!(report.model_catalog_cache, 1);
        assert_eq!(report.sourcing_owner_cache, 1);
        assert_eq!(report.superseded_cluster_runs, 1);
        assert_eq!(report.settled_content_edits, 1);

        // Active generation vector and latest cluster run / content edit survive.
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

        let remaining_edits: Vec<String> = sqlx::query_scalar("SELECT id FROM content_edits")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(remaining_edits, vec!["edit-2"]);

        db.close().await;
    }
}
