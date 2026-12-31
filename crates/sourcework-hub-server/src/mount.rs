//! Memory Hub router mounting and lifecycle handle (`HubConfig`, `HubHandle`,
//! `HubMountDeps`, `mount_hub`, `load_or_create_instance_id`).

use crate::audit_log::BatchedAuditLog;
use crate::blob_reader::{AllowedPathPolicy, CasBlobReader};
use crate::blob_staging::{BlobStagingConfig, FsBlobStaging};
use crate::ingestor::{AdoptedDocumentIndexer, CasHubIngestor};
use crate::manifest_adapter::SqlDocumentManifest;
use crate::memory_recall::HubMemoryRecall;
use crate::memory_sync_feed::SqlMemorySyncFeed;
use crate::memory_writer::SqlMemoryWriter;
use crate::provenance_lookup::SqlProvenanceLookup;
use crate::reindex_queue::{QueuedReindexAdapter, ReindexRunner};
use crate::repository::grant_store::SqlGrantStore;
use crate::review_queue::SqlReviewQueue;
use crate::search_adapter::HubPassageSearch;
use crate::source_reader::HubSourceReader;
use axum::Router;
use sourcework_core::application::ports::hybrid_search::HybridSearchFactory;
use sourcework_core::application::ports::{
    ContentAddressedStoragePort, DenyFilteredVectorSearch, EmbeddingPort, NamedBlobAdoption,
};
use sourcework_core::shared::persistence::Database;
use sourcework_core::shared::runtime::background::BackgroundTasks;
use sourcework_core::shared::runtime::jobs::JobRuntime;
use sourcework_hub::domain::{InstanceId, Sensitivity};
use sourcework_hub::ports::{
    AuditLog, BlobReader, BlobStaging, DocumentManifest, GrantStore, Ingestor, MemoryRecall,
    MemorySyncFeed, MemoryWriter, PassageSearch, ProvenanceLookup, ReviewQueue, SourceReader,
    WithdrawableReviewQueue,
};
use sourcework_hub::{Hub, HubSettings, MemoryWritePorts, ReadPorts, SyncPorts, UplinkPorts};
use sourcework_mcp::{BearerTokens, OriginHostPolicy};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

/// Configuration for mounting the Memory Hub HTTP router.
#[derive(Clone)]
pub struct HubConfig {
    /// Stable identity of this Sourcework instance stamped into fallback provenance.
    pub instance_id: InstanceId,
    /// Sensitivity applied to unfiled documents (zero space memberships).
    pub default_vault_sensitivity: Sensitivity,
    /// `Host` and `Origin` allowlist policy guarding `/mcp` and `/v1/blobs`.
    pub security: OriginHostPolicy,
    /// Timeout and runtime settings passed to [`Hub`].
    pub settings: HubSettings,
    /// Optional override for staged-blob directory/limits/TTL (defaults to
    /// `data_dir/hub_staging` with documented 256 MiB / 2 GiB / 24h bounds).
    pub staging: Option<BlobStagingConfig>,
    /// Optional callback notifying the host to index newly adopted documents.
    pub indexer: Option<Arc<dyn AdoptedDocumentIndexer>>,
}

impl std::fmt::Debug for HubConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HubConfig")
            .field("instance_id", &self.instance_id)
            .field("default_vault_sensitivity", &self.default_vault_sensitivity)
            .field("security", &self.security)
            .field("settings", &self.settings)
            .field("staging", &self.staging)
            .field("has_indexer", &self.indexer.is_some())
            .finish()
    }
}

impl Default for HubConfig {
    fn default() -> Self {
        Self {
            instance_id: sourcework_hub::generate_instance_id(),
            default_vault_sensitivity: Sensitivity::Personal,
            security: OriginHostPolicy::loopback(),
            settings: HubSettings::default(),
            staging: None,
            indexer: None,
        }
    }
}

/// Narrow dependencies required to mount the Memory Hub HTTP router without
/// referencing any desktop container or Tauri shell types.
pub struct HubMountDeps {
    pub database: Database,
    pub data_dir: PathBuf,
    pub vector_search: Arc<dyn DenyFilteredVectorSearch>,
    pub embedder: Arc<dyn EmbeddingPort>,
    pub hybrid_factory: Arc<dyn HybridSearchFactory>,
    pub content_storage: Arc<dyn NamedBlobAdoption>,
    pub file_access: Arc<dyn AllowedPathPolicy>,
    /// Fallback reindex runner + background scope used when `HubConfig::indexer`
    /// is `None`. Headless servers without a local embedding sidecar leave this
    /// `None` so adopted documents stay `pending` until desktop indexes them.
    pub default_reindex: Option<(Arc<dyn ReindexRunner>, Arc<BackgroundTasks>)>,
}

/// Mounted hub HTTP router plus lifecycle handles for graceful shutdown.
pub struct HubHandle {
    /// `axum::Router` serving stateless Streamable HTTP `/mcp`, `/v1/blobs`, and `/health`.
    pub router: Router,
    /// Core `Hub` façade (useful for in-process callers/tests).
    pub hub: Hub,
    /// Staged blob store handle (for explicit sweeps/inspection).
    pub staging: FsBlobStaging,
    /// Cancellation token callers can signal on shutdown.
    pub shutdown_token: CancellationToken,
    sweep_task: JoinHandle<()>,
    reindex: Option<Arc<QueuedReindexAdapter>>,
    background: Option<Arc<BackgroundTasks>>,
    jobs: Option<Arc<JobRuntime>>,
    audit: BatchedAuditLog,
}

impl HubHandle {
    /// Serves `router` around `hub`, for tests of the server's lifecycle.
    #[cfg(test)]
    pub fn for_tests(
        router: Router,
        hub: Hub,
        staging: FsBlobStaging,
        audit: BatchedAuditLog,
    ) -> Self {
        let shutdown_token = CancellationToken::new();
        let sweep_task = staging.spawn_sweep_loop(shutdown_token.clone());
        Self {
            router,
            hub,
            staging,
            shutdown_token,
            sweep_task,
            reindex: None,
            background: None,
            jobs: None,
            audit,
        }
    }

    /// Returns the default supervised reindex adapter owned by this hub handle,
    /// when `HubConfig::indexer` was not overridden and `default_reindex` was
    /// supplied.
    pub fn reindex_adapter(&self) -> Option<Arc<QueuedReindexAdapter>> {
        self.reindex.clone()
    }

    /// Attaches headless runtime resources owned by `mount_headless_hub` so
    /// [`Self::shutdown`] closes and drains them cleanly.
    pub(crate) fn with_headless_runtime(
        mut self,
        background: Arc<BackgroundTasks>,
        jobs: Arc<JobRuntime>,
    ) -> Self {
        self.background = Some(background);
        self.jobs = Some(jobs);
        self
    }

    /// Triggers cancellation, stops the periodic staging sweep, drains
    /// in-flight adopted-document indexing tasks and headless background work,
    /// and drains all queued audit records to SQLite.
    pub async fn shutdown(self) {
        self.shutdown_token.cancel();
        if let Err(err) = self.sweep_task.await {
            tracing::warn!(error = %err, "Hub staging sweep task exited abnormally");
        }
        if let Some(reindex) = self.reindex {
            reindex.shutdown().await;
        }
        if let Some(jobs) = self.jobs {
            jobs.close();
            jobs.drain().await;
        }
        if let Some(background) = self.background {
            background.close();
            background.wait().await;
        }
        self.audit.shutdown().await;
    }
}

/// Mounts the Memory Hub over narrow persistence, search, CAS, and path-policy
/// ports. Shared by Sourcework Desktop and headless `bin/sourcework-hub`.
pub fn mount_hub(deps: HubMountDeps, config: HubConfig) -> HubHandle {
    let database = deps.database;
    let search: Arc<dyn PassageSearch> = Arc::new(HubPassageSearch::new(
        database.clone(),
        deps.vector_search,
        deps.embedder,
        deps.hybrid_factory,
        config.default_vault_sensitivity,
        config.instance_id.clone(),
    ));
    let reader: Arc<dyn SourceReader> = Arc::new(HubSourceReader::new(
        database.clone(),
        config.default_vault_sensitivity,
        config.instance_id.clone(),
    ));
    let recall: Arc<dyn MemoryRecall> = Arc::new(HubMemoryRecall::new(
        database.clone(),
        config.instance_id.clone(),
    ));

    let staging_config = config
        .staging
        .unwrap_or_else(|| BlobStagingConfig::for_data_dir(&deps.data_dir));
    let staging_store = FsBlobStaging::new(database.clone(), staging_config);
    let shutdown_token = CancellationToken::new();

    let (indexer, owned_reindex): (
        Option<Arc<dyn AdoptedDocumentIndexer>>,
        Option<Arc<QueuedReindexAdapter>>,
    ) = match config.indexer {
        Some(custom) => (Some(custom), None),
        None => match deps.default_reindex {
            Some((runner, background)) => {
                let adapter = Arc::new(QueuedReindexAdapter::new(
                    &background,
                    shutdown_token.clone(),
                    runner,
                ));
                let trait_obj: Arc<dyn AdoptedDocumentIndexer> = adapter.clone();
                (Some(trait_obj), Some(adapter))
            }
            None => (None, None),
        },
    };

    let mut ingestor_impl = CasHubIngestor::new(
        database.clone(),
        Arc::clone(&deps.content_storage),
        staging_store.clone(),
        config.instance_id.clone(),
    );
    if let Some(indexer) = indexer {
        ingestor_impl = ingestor_impl.with_indexer(indexer);
    }

    let review_queue = Arc::new(SqlReviewQueue::new(database.clone()));
    let provenance_lookup: Arc<dyn ProvenanceLookup> = Arc::new(SqlProvenanceLookup::new(
        database.clone(),
        config.default_vault_sensitivity,
    ));
    let memory_writer: Arc<dyn MemoryWriter> = Arc::new(SqlMemoryWriter::new(
        database.clone(),
        config.instance_id.clone(),
    ));
    let manifest: Arc<dyn DocumentManifest> = Arc::new(SqlDocumentManifest::new(
        database.clone(),
        config.default_vault_sensitivity,
        config.instance_id.clone(),
    ));
    let memory_feed: Arc<dyn MemorySyncFeed> = Arc::new(SqlMemorySyncFeed::new(database.clone()));
    let content_storage_port: Arc<dyn ContentAddressedStoragePort> = deps.content_storage;
    let blob_reader: Arc<dyn BlobReader> = Arc::new(
        CasBlobReader::new(database.clone(), config.default_vault_sensitivity)
            .with_data_dir(deps.data_dir)
            .with_content_storage(content_storage_port)
            .with_file_access(deps.file_access),
    );

    let audit_writer = BatchedAuditLog::start(database.clone());
    let audit: Arc<dyn AuditLog> = Arc::new(audit_writer.clone());
    let hub = Hub::builder(
        config.instance_id.clone(),
        ReadPorts {
            search,
            reader,
            recall,
        },
        audit,
    )
    .settings(config.settings)
    .with_uplink(UplinkPorts {
        staging: Arc::new(staging_store.clone()) as Arc<dyn BlobStaging>,
        ingestor: Arc::new(ingestor_impl) as Arc<dyn Ingestor>,
    })
    .with_memory_writes(MemoryWritePorts {
        queue: Arc::clone(&review_queue) as Arc<dyn ReviewQueue>,
        provenance: provenance_lookup,
        writer: Some(memory_writer),
        withdraw: Some(review_queue as Arc<dyn WithdrawableReviewQueue>),
    })
    .with_sync(SyncPorts {
        manifest,
        memory_feed,
        blobs: blob_reader,
    })
    .build();

    let sweep_task = staging_store.spawn_sweep_loop(shutdown_token.clone());

    let grant_store: Arc<dyn GrantStore> = Arc::new(SqlGrantStore::new(database));
    let authenticator = Arc::new(BearerTokens::new(grant_store));
    let router = sourcework_mcp::router(hub.clone(), authenticator, config.security);

    HubHandle {
        router,
        hub,
        staging: staging_store,
        shutdown_token,
        sweep_task,
        reindex: owned_reindex,
        background: None,
        jobs: None,
        audit: audit_writer,
    }
}

/// Loads or creates the persistent [`InstanceId`] stored in `data_dir/.sourcework-instance-id`.
/// Sourcework Desktop and the headless `sourcework-hub` binary share it.
pub fn load_or_create_instance_id(data_dir: &Path) -> std::result::Result<InstanceId, String> {
    use std::io::Write;
    let path = data_dir.join(".sourcework-instance-id");
    if path.exists() {
        let raw = std::fs::read_to_string(&path)
            .map_err(|err| format!("failed to read instance id {}: {err}", path.display()))?;
        return InstanceId::new(raw.trim().to_owned())
            .map_err(|err| format!("invalid instance id in {}: {err}", path.display()));
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|err| format!("failed to create {}: {err}", parent.display()))?;
        }
    }
    let id = sourcework_hub::generate_instance_id();
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|err| format!("failed to create instance id {}: {err}", path.display()))?;
    writeln!(file, "{}", id.as_str())
        .and_then(|()| file.flush())
        .map_err(|err| format!("failed to write instance id {}: {err}", path.display()))?;
    Ok(id)
}
