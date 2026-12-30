//! Memory Hub dependency wiring and mount entry point.
//!
//! This is the only file in `features::hub` that names `interfaces::di::Container`
//! and adds the single `Container::hub()` accessor (design §12).

use crate::features::hub::audit_log::BatchedAuditLog;
use crate::features::hub::blob_reader::CasBlobReader;
use crate::features::hub::blob_staging::{BlobStagingConfig, FsBlobStaging};
use crate::features::hub::commands::host_spoke::compose_host_status;
use crate::features::hub::commands::map_hub_err;
use crate::features::hub::dto::HubHostStatusDto;
use crate::features::hub::ingestor::{AdoptedDocumentIndexer, CasHubIngestor};
use crate::features::hub::manifest_adapter::SqlDocumentManifest;
use crate::features::hub::memory_recall::HubMemoryRecall;
use crate::features::hub::memory_sync_feed::SqlMemorySyncFeed;
use crate::features::hub::memory_writer::SqlMemoryWriter;
use crate::features::hub::provenance_lookup::SqlProvenanceLookup;
use crate::features::hub::reindex_queue::{
    ReindexQueue, ReindexRunner, HUB_REINDEX_MAX_CONCURRENCY, HUB_REINDEX_SHUTDOWN_DRAIN_TIMEOUT,
};
use crate::features::hub::repository::control_store::{self, HubHostSettingsRow};
use crate::features::hub::repository::grant_store::SqlGrantStore;
use crate::features::hub::repository::manifest_repo;
use crate::features::hub::repository::spoke_store::{self, SpokeRole};
use crate::features::hub::repository::waiting_documents;
use crate::features::hub::review_queue::SqlReviewQueue;
use crate::features::hub::runtime_host::{HubHostController, HubHostRuntimeState, UI_DRAIN};
use crate::features::hub::search_adapter::HubPassageSearch;
use crate::features::hub::source_reader::HubSourceReader;
use crate::interfaces::di::Container;
use async_trait::async_trait;
use axum::Router;
use sourcework_core::application::ports::EmbeddingPort;
use sourcework_core::shared::error::{is_about_the_file, AppError, Result};
use sourcework_core::shared::ipc::ApiError;
use sourcework_hub::domain::{InstanceId, Sensitivity};
use sourcework_hub::ports::{
    AuditLog, BlobReader, BlobStaging, DocumentManifest, GrantStore, Ingestor, MemoryRecall,
    MemorySyncFeed, MemoryWriter, PassageSearch, ProvenanceLookup, ReviewQueue, SourceReader,
};
use sourcework_hub::{Hub, HubSettings, MemoryWritePorts, ReadPorts, SyncPorts, UplinkPorts};
use sourcework_mcp::{Authenticator, BearerTokens, OriginHostPolicy};
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::MutexGuard;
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
    reindex: Option<Arc<ContainerReindexAdapter>>,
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
            audit,
        }
    }

    /// Returns the default supervised reindex adapter owned by this hub handle,
    /// when `HubConfig::indexer` was not overridden.
    pub(crate) fn reindex_adapter(&self) -> Option<Arc<ContainerReindexAdapter>> {
        self.reindex.clone()
    }

    /// Triggers cancellation, stops the periodic staging sweep, drains
    /// in-flight adopted-document indexing tasks up to the shutdown timeout,
    /// and drains all queued audit records to SQLite.
    pub async fn shutdown(self) {
        self.shutdown_token.cancel();
        if let Err(err) = self.sweep_task.await {
            tracing::warn!(error = %err, "Hub staging sweep task exited abnormally");
        }
        if let Some(reindex) = self.reindex {
            reindex.shutdown().await;
        }
        self.audit.shutdown().await;
    }
}

/// Mounts the Memory Hub over `container`'s existing database, content-addressed
/// storage, vector index, embedder, and `HybridSearchFactory`.
pub fn mount_hub(container: &Container, config: HubConfig) -> HubHandle {
    let database = container.database().clone();
    let vector_search = Arc::clone(container.search.vector_search());
    let hybrid_factory = container.search.hybrid_search_factory();
    let content_storage = Arc::clone(container.indexing.content_storage());
    let embedder: Arc<dyn EmbeddingPort> = Arc::new(LazyContainerEmbedder {
        container: container.clone(),
    });

    let search: Arc<dyn PassageSearch> = Arc::new(HubPassageSearch::new(
        database.clone(),
        vector_search,
        embedder,
        hybrid_factory,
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
        .unwrap_or_else(|| BlobStagingConfig::for_data_dir(container.core.data_dir()));
    let staging_store = FsBlobStaging::new(database.clone(), staging_config);
    let shutdown_token = CancellationToken::new();
    let (indexer, owned_reindex): (
        Arc<dyn AdoptedDocumentIndexer>,
        Option<Arc<ContainerReindexAdapter>>,
    ) = match config.indexer {
        Some(custom) => (custom, None),
        None => {
            let adapter = Arc::new(ContainerReindexAdapter::new(
                container,
                shutdown_token.clone(),
            ));
            let trait_obj: Arc<dyn AdoptedDocumentIndexer> = adapter.clone();
            (trait_obj, Some(adapter))
        }
    };
    let ingestor_impl = CasHubIngestor::new(
        database.clone(),
        Arc::clone(&content_storage),
        staging_store.clone(),
        config.instance_id.clone(),
    )
    .with_indexer(indexer);

    let review_queue: Arc<dyn ReviewQueue> = Arc::new(SqlReviewQueue::new(database.clone()));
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
    let blob_reader: Arc<dyn BlobReader> = Arc::new(
        CasBlobReader::new(database.clone(), config.default_vault_sensitivity)
            .with_data_dir(container.core.data_dir().clone())
            .with_content_storage(content_storage)
            .with_file_access(Arc::clone(container.core.file_access_config())),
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
        queue: review_queue,
        provenance: provenance_lookup,
        writer: Some(memory_writer),
    })
    .with_sync(SyncPorts {
        manifest,
        memory_feed,
        blobs: blob_reader,
    })
    .build();

    let sweep_task = staging_store.spawn_sweep_loop(shutdown_token.clone());

    let grant_store: Arc<dyn GrantStore> = Arc::new(SqlGrantStore::new(database));
    let authenticator: Arc<dyn Authenticator> = Arc::new(BearerTokens::new(grant_store));
    let router = sourcework_mcp::router(hub.clone(), authenticator, config.security);

    HubHandle {
        router,
        hub,
        staging: staging_store,
        shutdown_token,
        sweep_task,
        reindex: owned_reindex,
        audit: audit_writer,
    }
}

/// Single `Container` accessor for the hub feature (design §12).
impl Container {
    pub fn hub(&self, config: HubConfig) -> HubHandle {
        mount_hub(self, config)
    }
}

/// Defers loading the embedding model until a search query runs, so the hub
/// starts cleanly with no embedding model configured (and degrades to lexical
/// search with `Degradation::EmbeddingsUnavailable` when loading fails).
struct LazyContainerEmbedder {
    container: Container,
}

#[async_trait]
impl EmbeddingPort for LazyContainerEmbedder {
    async fn embed_single(&self, text: &str) -> Result<Vec<f32>> {
        self.container
            .get_or_load_embedding()
            .await?
            .embed_single(text)
            .await
    }

    async fn embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        self.container
            .get_or_load_embedding()
            .await?
            .embed_batch(texts)
            .await
    }

    async fn embed_query(&self, text: &str) -> Result<Vec<f32>> {
        self.container
            .get_or_load_embedding()
            .await?
            .embed_query(text)
            .await
    }

    fn model_identity(&self) -> String {
        self.container
            .search
            .embedding_identity()
            .unwrap_or_default()
    }

    fn dimension(&self) -> usize {
        self.container.search.vector_search().dimension()
    }

    async fn is_ready(&self) -> Result<bool> {
        match self.container.get_or_load_embedding().await {
            Ok(model) => model.is_ready().await,
            Err(_) => Ok(false),
        }
    }
}

struct ContainerReindexRunner {
    container: Container,
}

#[async_trait]
impl ReindexRunner for ContainerReindexRunner {
    async fn reindex(&self, document_id: &str) -> Result<()> {
        // Held for the reindex, so the model is not unloaded as idle midway.
        let _model = self.container.get_or_load_embedding().await?;
        let indexed = self
            .container
            .reindex_document_use_case()
            .execute(document_id.to_owned())
            .await;
        if let Err(error) = &indexed {
            if is_about_the_file(error) {
                if let Err(mark_error) =
                    waiting_documents::mark_failed(self.container.database(), document_id, error)
                        .await
                {
                    tracing::warn!(
                        document_id,
                        error = %mark_error,
                        "Could not record failed status for adopted hub document"
                    );
                }
            }
        }
        indexed.map(|_| ())
    }
}

/// Default [`AdoptedDocumentIndexer`] delegating newly adopted hub documents
/// to Sourcework's existing `ReindexDocumentUseCase` via `Container` (no direct
/// `features::indexing` dependency).
#[derive(Clone)]
pub(crate) struct ContainerReindexAdapter {
    queue: ReindexQueue,
}

impl ContainerReindexAdapter {
    pub(crate) fn new(container: &Container, shutdown: CancellationToken) -> Self {
        let runner: Arc<dyn ReindexRunner> = Arc::new(ContainerReindexRunner {
            container: container.clone(),
        });
        let queue = ReindexQueue::start(
            container.core.background(),
            shutdown,
            runner,
            HUB_REINDEX_MAX_CONCURRENCY,
            HUB_REINDEX_SHUTDOWN_DRAIN_TIMEOUT,
        );
        Self { queue }
    }

    pub(crate) async fn shutdown(&self) {
        self.queue.shutdown().await;
    }
}

#[async_trait]
impl AdoptedDocumentIndexer for ContainerReindexAdapter {
    async fn queue_indexing(
        &self,
        document_id: &str,
        _library_path: &std::path::Path,
        _target_vault: Option<&str>,
    ) -> bool {
        self.queue.enqueue(document_id)
    }
}

/// The one indexer the app uses for documents that arrive through the Hub, by
/// its own server or by sync, so [`HUB_REINDEX_MAX_CONCURRENCY`] covers both.
///
/// It lasts as long as the app and is not the server's own: restarting the
/// server for a changed setting must not drop documents waiting to be indexed,
/// and quitting must not spend the server's two seconds on indexing before the
/// audit records are saved.
pub fn app_indexer(
    container: &Container,
    controller: &HubHostController,
) -> Arc<dyn AdoptedDocumentIndexer> {
    controller.indexer_or_init(|| {
        Arc::new(ContainerReindexAdapter::new(
            container,
            container.core.background().token().child_token(),
        ))
    })
}

/// Starts (or restarts) the optional in-app Memory Hub HTTP server from persisted
/// `hub_host_settings`. A server that is running already goes on as it was if it
/// cannot move to the saved address.
pub async fn start_in_app_host(
    container: &Container,
    controller: &HubHostController,
) -> Result<HubHostStatusDto> {
    let guard = controller.lock_lifecycle().await;
    match start_with_saved_settings_locked(container, controller, &guard, true).await? {
        HostStartOutcome::Running(started) => {
            apply_later_changes_locked(container, controller, &guard, started, true).await
        }
        HostStartOutcome::Stopped(runtime, settings) => Ok(compose_host_status(runtime, settings)),
    }
}

/// Moves an already-running in-app server to a new bind address without
/// resurrecting a server that was concurrently stopped or switched to Spoke
/// mode. If the new address cannot bind, the previous listener stays up.
pub async fn move_in_app_host(
    container: &Container,
    controller: &HubHostController,
) -> Result<HubHostStatusDto> {
    let guard = controller.lock_lifecycle().await;
    match start_with_saved_settings_locked(container, controller, &guard, false).await? {
        HostStartOutcome::Running(started) => {
            apply_later_changes_locked(container, controller, &guard, started, false).await
        }
        HostStartOutcome::Stopped(runtime, settings) => Ok(compose_host_status(runtime, settings)),
    }
}

/// Restarts the running server after a change to what it serves or to whom it
/// lets in. If that fails the server is stopped, since it would otherwise go on
/// serving by the settings that were just replaced. Respects a concurrent stop
/// or Spoke-mode switch instead of resurrecting the server.
pub async fn restart_in_app_host(
    container: &Container,
    controller: &HubHostController,
) -> Result<HubHostStatusDto> {
    let guard = controller.lock_lifecycle().await;
    match restart_or_stop_locked(container, controller, &guard).await? {
        HostStartOutcome::Running(restarted) => {
            apply_later_changes_locked(container, controller, &guard, restarted, false).await
        }
        HostStartOutcome::Stopped(runtime, settings) => Ok(compose_host_status(runtime, settings)),
    }
}

/// Starts the in-app Memory Hub on app launch when `auto_start` is enabled and
/// this Sourcework is in Hub mode. Does not require `enabled` to have been left on
/// from the prior session, so manually stopping once does not permanently break
/// "Start automatically when Sourcework opens".
pub async fn maybe_auto_start_in_app_host(container: &Container, controller: &HubHostController) {
    let host_cfg = match control_store::load_host_settings(container.database()).await {
        Ok(cfg) => cfg,
        Err(error) => {
            tracing::warn!(%error, "Could not load Memory Hub host settings for auto-start");
            return;
        }
    };
    if !host_cfg.auto_start {
        return;
    }
    match spoke_store::load_spoke_settings(container.database()).await {
        Ok(connection) if connection.role == SpokeRole::Spoke => {
            return;
        }
        Err(error) => {
            tracing::warn!(%error, "Could not load Memory Hub role for auto-start");
            return;
        }
        Ok(_) => {}
    }
    if let Err(error) = start_in_app_host(container, controller).await {
        tracing::warn!(%error, "Failed to auto-start in-app Memory Hub host");
    }
}

/// A server that has just started, and the settings it started with.
type StartedHost = (HubHostRuntimeState, HubHostSettingsRow);

enum HostStartOutcome {
    Running(StartedHost),
    Stopped(HubHostRuntimeState, HubHostSettingsRow),
}

/// Reconciles settings that changed while the server was starting (e.g., an
/// unfiled sensitivity change, a stop request, or a switch to Spoke mode).
async fn apply_later_changes_locked(
    container: &Container,
    controller: &HubHostController,
    guard: &MutexGuard<'_, ()>,
    started: StartedHost,
    reject_spoke: bool,
) -> Result<HubHostStatusDto> {
    let (mut runtime, mut serving) = started;
    loop {
        let connection = spoke_store::load_spoke_settings(container.database()).await;
        if connection.is_ok_and(|c| c.role == SpokeRole::Spoke) {
            let stopped = controller.stop_with_guard(guard, UI_DRAIN).await;
            let _ = control_store::set_host_enabled(container.database(), false).await;
            let mut settings = control_store::load_host_settings(container.database())
                .await
                .unwrap_or(serving);
            settings.enabled = false;
            if reject_spoke {
                return Err(AppError::InvalidInput(
                    "This Sourcework is connected to a Hub as a Spoke. Switch it to Hub mode to run \
                     its own server."
                        .into(),
                ));
            }
            return Ok(compose_host_status(stopped, settings));
        }
        let saved = control_store::load_host_settings(container.database()).await;
        if let Ok(saved) = saved {
            if !saved.enabled {
                let stopped = controller.stop_with_guard(guard, UI_DRAIN).await;
                return Ok(compose_host_status(stopped, saved));
            }
            if saved.exposes_the_same_as(&serving) {
                return Ok(compose_host_status(runtime, serving));
            }
        }
        match restart_or_stop_locked(container, controller, guard).await? {
            HostStartOutcome::Running((next_runtime, next_serving)) => {
                runtime = next_runtime;
                serving = next_serving;
            }
            HostStartOutcome::Stopped(stopped_runtime, stopped_settings) => {
                return Ok(compose_host_status(stopped_runtime, stopped_settings));
            }
        }
    }
}

async fn restart_or_stop_locked(
    container: &Container,
    controller: &HubHostController,
    guard: &MutexGuard<'_, ()>,
) -> Result<HostStartOutcome> {
    match start_with_saved_settings_locked(container, controller, guard, false).await {
        Ok(outcome) => Ok(outcome),
        Err(err) => {
            let reason = ApiError::sanitized_reason(err);
            let message = format!(
                "Your change is saved, but the server could not restart with it and was \
                 stopped. {reason}"
            );
            controller
                .stop_after_failure_with_guard(guard, message.clone())
                .await;
            Err(AppError::InvalidInput(message))
        }
    }
}

/// Wires `mount_hub` against the live desktop [`Container`] and serves it while
/// holding `controller.lock_lifecycle()`.
async fn start_with_saved_settings_locked(
    container: &Container,
    controller: &HubHostController,
    guard: &MutexGuard<'_, ()>,
    force_enable: bool,
) -> Result<HostStartOutcome> {
    let connection = spoke_store::load_spoke_settings(container.database()).await?;
    let mut settings = control_store::load_host_settings(container.database())
        .await
        .map_err(map_hub_err)?;
    if connection.role == SpokeRole::Spoke {
        let stopped = controller.stop_with_guard(guard, UI_DRAIN).await;
        if settings.enabled {
            let _ = control_store::set_host_enabled(container.database(), false).await;
            settings.enabled = false;
        }
        if force_enable {
            return Err(AppError::InvalidInput(
                "This Sourcework is connected to a Hub as a Spoke. Switch it to Hub mode to run its \
                 own server."
                    .into(),
            ));
        }
        return Ok(HostStartOutcome::Stopped(stopped, settings));
    }
    if !force_enable && !settings.enabled {
        let stopped = controller.stop_with_guard(guard, UI_DRAIN).await;
        return Ok(HostStartOutcome::Stopped(stopped, settings));
    }
    let bind_addr: SocketAddr = settings.bind_addr.parse().map_err(|err| {
        AppError::InvalidInput(format!(
            "Invalid bind address '{}': {err}",
            settings.bind_addr
        ))
    })?;
    let data_dir = container.core.data_dir().to_path_buf();
    let instance_id = tokio::task::spawn_blocking(move || load_or_create_instance_id(&data_dir))
        .await
        .map_err(|err| {
            tracing::warn!(%err, "Memory Hub instance ID task failed");
            AppError::InternalError(
                "Could not load the local Memory Hub identity. Check permissions on the Sourcework \
                 data folder."
                    .into(),
            )
        })?
        .map_err(|err| {
            tracing::warn!(%err, "Failed to load or create Memory Hub instance ID");
            AppError::InternalError(
                "Could not load the local Memory Hub identity. Check permissions on the Sourcework \
                 data folder."
                    .into(),
            )
        })?;

    let mut security = OriginHostPolicy::loopback();
    for host in &settings.allow_hosts {
        security = security.with_host(host).map_err(|err| {
            AppError::InvalidInput(format!("Invalid allowed host '{host}': {err}"))
        })?;
    }
    for origin in &settings.allow_origins {
        security = security.with_origin(origin).map_err(|err| {
            AppError::InvalidInput(format!("Invalid allowed origin '{origin}': {err}"))
        })?;
    }

    // Spokes that already synced learn that unfiled documents gained or lost
    // visibility only from this, so a server that cannot record it must not run.
    manifest_repo::sync_default_vault_sensitivity(
        container.database(),
        settings.default_vault_sensitivity,
    )
    .await
    .map_err(map_hub_err)?;

    let handle = mount_hub(
        container,
        HubConfig {
            instance_id,
            default_vault_sensitivity: settings.default_vault_sensitivity,
            security,
            settings: HubSettings::default(),
            staging: None,
            indexer: Some(app_indexer(container, controller)),
        },
    );

    let runtime = controller
        .start_with_guard(guard, bind_addr, handle)
        .await?;
    if force_enable && !settings.enabled {
        control_store::set_host_enabled(container.database(), true)
            .await
            .map_err(map_hub_err)?;
        settings.enabled = true;
    }
    Ok(HostStartOutcome::Running((runtime, settings)))
}

/// Loads or creates the persistent [`InstanceId`] stored in `data_dir/.sourcework-instance-id`.
/// The app and the headless `sourcework-hub` share it.
pub fn load_or_create_instance_id(
    data_dir: &std::path::Path,
) -> std::result::Result<InstanceId, String> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::common::migrated_database;

    #[tokio::test]
    async fn stopping_the_apps_server_leaves_its_indexer_running() {
        let tmp = tempfile::tempdir().unwrap();
        let database = migrated_database(tmp.path().join("app.db")).await.unwrap();
        let container = Container::new(
            database.database().clone(),
            None,
            tmp.path().to_path_buf(),
            Arc::default(),
        )
        .await
        .unwrap();
        let controller = HubHostController::new();
        let indexer = app_indexer(&container, &controller);
        let server = mount_hub(
            &container,
            HubConfig {
                indexer: Some(Arc::clone(&indexer)),
                ..HubConfig::default()
            },
        );

        server.shutdown().await;

        let path = std::path::Path::new("saved.txt");
        assert!(indexer.queue_indexing("saved", path, None).await);
        assert!(Arc::ptr_eq(&indexer, &app_indexer(&container, &controller)));
        container.core.background().close();
        container.core.background().wait().await;
        assert!(!indexer.queue_indexing("too-late", path, None).await);
    }

    #[test]
    fn restart_reason_sanitizes_database_errors_and_preserves_invalid_input() {
        let input = ApiError::sanitized_reason(AppError::InvalidInput(
            "Could not bind Memory Hub to 127.0.0.1:7420: address in use".into(),
        ));
        assert_eq!(
            input,
            "Could not bind Memory Hub to 127.0.0.1:7420: address in use"
        );

        let schema = ApiError::sanitized_reason(AppError::Database(
            "failed to load hub host settings: no such table: hub_host_settings".into(),
        ));
        assert!(schema.starts_with("Database error"));
        assert!(
            !schema.contains("hub_host_settings"),
            "schema detail leaked: {schema}"
        );

        let busy = ApiError::sanitized_reason(AppError::DatabaseBusy(
            "failed to begin write tx: database is locked".into(),
        ));
        assert!(busy.starts_with("Database busy"));
    }

    async fn test_container() -> (tempfile::TempDir, Container, HubHostController) {
        let tmp = tempfile::tempdir().unwrap();
        let database = migrated_database(tmp.path().join("app.db")).await.unwrap();
        let container = Container::new(
            database.database().clone(),
            None,
            tmp.path().to_path_buf(),
            Arc::default(),
        )
        .await
        .unwrap();
        (tmp, container, HubHostController::new())
    }

    #[tokio::test]
    async fn maybe_auto_start_runs_after_manual_stop_and_skips_spoke_mode() {
        let (_tmp, container, controller) = test_container().await;
        control_store::save_host_config(
            container.database(),
            &control_store::HubHostConfig {
                enabled: false,
                auto_start: true,
                bind_addr: "127.0.0.1:0".into(),
                allow_hosts: Vec::new(),
                allow_origins: Vec::new(),
            },
        )
        .await
        .unwrap();

        // Even after a manual stop left `enabled = false`, `auto_start = true`
        // starts the host on launch.
        maybe_auto_start_in_app_host(&container, &controller).await;
        assert!(matches!(
            controller.status().await,
            HubHostRuntimeState::Running { .. }
        ));
        assert!(
            control_store::load_host_settings(container.database())
                .await
                .unwrap()
                .enabled
        );

        // Manually stop again, then switch to Spoke mode -> auto-start skips cleanly.
        crate::features::hub::commands::host_spoke::hub_stop_host_impl(
            container.database(),
            &controller,
        )
        .await
        .unwrap();
        assert_eq!(controller.status().await, HubHostRuntimeState::Stopped);
        spoke_store::save_spoke_settings(
            container.database(),
            &spoke_store::SpokeSettings {
                role: SpokeRole::Spoke,
                hub_url: Some("https://hub.example.com".into()),
                credential_ref: None,
                memory_forwarding: spoke_store::MemoryForwarding::Off,
                allow_insecure_http: false,
            },
        )
        .await
        .unwrap();
        maybe_auto_start_in_app_host(&container, &controller).await;
        assert_eq!(controller.status().await, HubHostRuntimeState::Stopped);

        // Back in Hub mode with `auto_start = false` -> does not auto-start.
        spoke_store::save_spoke_settings(
            container.database(),
            &spoke_store::SpokeSettings {
                role: SpokeRole::Hub,
                hub_url: None,
                credential_ref: None,
                memory_forwarding: spoke_store::MemoryForwarding::Off,
                allow_insecure_http: false,
            },
        )
        .await
        .unwrap();
        control_store::save_host_config(
            container.database(),
            &control_store::HubHostConfig {
                enabled: false,
                auto_start: false,
                bind_addr: "127.0.0.1:0".into(),
                allow_hosts: Vec::new(),
                allow_origins: Vec::new(),
            },
        )
        .await
        .unwrap();
        maybe_auto_start_in_app_host(&container, &controller).await;
        assert_eq!(controller.status().await, HubHostRuntimeState::Stopped);
    }

    #[tokio::test]
    async fn restart_and_move_never_resurrect_stopped_or_spoke_host_and_start_stop_stay_consistent()
    {
        let (_tmp, container, controller) = test_container().await;
        control_store::save_host_config(
            container.database(),
            &control_store::HubHostConfig {
                enabled: false,
                auto_start: false,
                bind_addr: "127.0.0.1:0".into(),
                allow_hosts: Vec::new(),
                allow_origins: Vec::new(),
            },
        )
        .await
        .unwrap();

        let started = start_in_app_host(&container, &controller).await.unwrap();
        assert_eq!(started.state, "running");
        assert!(started.enabled);

        crate::features::hub::commands::host_spoke::hub_stop_host_impl(
            container.database(),
            &controller,
        )
        .await
        .unwrap();
        assert_eq!(controller.status().await, HubHostRuntimeState::Stopped);

        // A late restart or address move after stop must NOT resurrect the host.
        let after_restart = restart_in_app_host(&container, &controller).await.unwrap();
        assert_eq!(after_restart.state, "stopped");
        assert!(!after_restart.enabled);
        assert_eq!(controller.status().await, HubHostRuntimeState::Stopped);

        let after_move = move_in_app_host(&container, &controller).await.unwrap();
        assert_eq!(after_move.state, "stopped");
        assert!(!after_move.enabled);
        assert_eq!(controller.status().await, HubHostRuntimeState::Stopped);

        // Concurrent start + stop serialize cleanly so DB `enabled` always
        // matches runtime state.
        let (start_res, stop_res) = tokio::join!(
            start_in_app_host(&container, &controller),
            crate::features::hub::commands::host_spoke::hub_stop_host_impl(
                container.database(),
                &controller,
            ),
        );
        start_res.unwrap();
        stop_res.unwrap();

        let final_runtime = controller.status().await;
        let final_settings = control_store::load_host_settings(container.database())
            .await
            .unwrap();
        let is_running = matches!(final_runtime, HubHostRuntimeState::Running { .. });
        assert_eq!(
            is_running, final_settings.enabled,
            "runtime state ({final_runtime:?}) diverged from persisted enabled={}",
            final_settings.enabled
        );
        controller.stop(UI_DRAIN).await;
    }

    #[tokio::test]
    async fn instance_id_io_error_does_not_leak_data_dir_path() {
        let (tmp, container, controller) = test_container().await;
        // A directory at `.sourcework-instance-id` forces `read_to_string` to fail
        // with an OS error whose raw string mentions `tmp.path()`.
        std::fs::create_dir(tmp.path().join(".sourcework-instance-id")).unwrap();
        control_store::save_host_config(
            container.database(),
            &control_store::HubHostConfig {
                enabled: false,
                auto_start: false,
                bind_addr: "127.0.0.1:0".into(),
                allow_hosts: Vec::new(),
                allow_origins: Vec::new(),
            },
        )
        .await
        .unwrap();

        let err = start_in_app_host(&container, &controller)
            .await
            .unwrap_err();
        let msg = ApiError::sanitized_reason(err);
        let dir_str = tmp.path().display().to_string();
        assert!(
            !msg.contains(&dir_str) && !msg.contains(".sourcework-instance-id"),
            "data_dir path leaked into IPC error: {msg}"
        );
    }
}
