//! Memory Hub desktop dependency wiring and in-app host lifecycle orchestration.
//!
//! All Tauri-free Hub engine code lives in `sourcework-hub-server`. This module
//! passes ONLY narrow handles from [`Container`] (never cloning `Container`
//! into long-lived Hub adapters) and coordinates the optional in-app HTTP host
//! lifecycle with persisted settings.

use crate::interfaces::di::states::HubState;
use crate::interfaces::di::Container;
use sourcework_core::shared::error::{AppError, Result};
use sourcework_core::shared::ipc::ApiError;
use sourcework_hub::domain::InstanceId;
use sourcework_hub::HubSettings;
use sourcework_hub_server::commands::host_spoke::compose_host_status;
use sourcework_hub_server::commands::map_hub_err;
use sourcework_hub_server::dto::HubHostStatusDto;
use sourcework_hub_server::ingestor::AdoptedDocumentIndexer;
use sourcework_hub_server::mount::{
    load_or_create_instance_id, mount_hub as mount_server_hub, HubConfig, HubHandle, HubMountDeps,
};
use sourcework_hub_server::reindex_queue::QueuedReindexAdapter;
use sourcework_hub_server::repository::control_store::{self, HubHostSettingsRow};
use sourcework_hub_server::repository::manifest_repo;
use sourcework_hub_server::repository::spoke_store::{self, SpokeRole};
use sourcework_hub_server::runtime_host::{HubHostController, HubHostRuntimeState, UI_DRAIN};
use sourcework_hub_server::spoke_jobs::{register_hub_spoke_jobs, HubSpokeJobDeps};
use sourcework_mcp::OriginHostPolicy;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::MutexGuard;
use tokio_util::sync::CancellationToken;

/// Mounts the Memory Hub over `container`'s narrow database, CAS, vector index,
/// lazy embedder, `HybridSearchFactory`, and file-access policy handles.
pub fn mount_hub(container: &Container, config: HubConfig) -> HubHandle {
    let deps = HubMountDeps {
        database: container.database().clone(),
        data_dir: container.core.data_dir().clone(),
        vector_search: container.hub_vector_search(),
        embedder: container.hub_embedder(),
        hybrid_factory: container.search.hybrid_search_factory(),
        content_storage: Arc::clone(container.indexing.named_blob_adoption()),
        file_access: container.hub_path_policy(),
        reindex_runner: container.hub_reindex_runner(),
        background: Arc::clone(container.core.background()),
    };
    mount_server_hub(deps, config)
}

/// Registers the durable `hub.uplink`, `hub.memory_forward`, and `hub.pull_sync`
/// job handlers on `container.jobs()` and installs their trigger.
///
/// Pulled documents are indexed by `indexer`, so a server in the same process
/// shares its limit; without one they get an indexer of their own.
pub async fn register_desktop_hub_jobs(
    container: &Container,
    instance_id: InstanceId,
    shutdown_token: CancellationToken,
    indexer: Option<Arc<dyn AdoptedDocumentIndexer>>,
) {
    let reindex_adapter = indexer.unwrap_or_else(|| {
        Arc::new(QueuedReindexAdapter::new(
            container.core.background(),
            shutdown_token,
            container.hub_reindex_runner(),
        )) as Arc<dyn AdoptedDocumentIndexer>
    });
    let trigger = register_hub_spoke_jobs(
        HubSpokeJobDeps {
            database: container.database().clone(),
            data_dir: container.core.data_dir().clone(),
            content_storage: Arc::clone(container.indexing.named_blob_adoption()),
            jobs: Arc::clone(container.jobs()),
        },
        instance_id,
        reindex_adapter,
    )
    .await;
    container.set_hub_spoke_trigger(trigger);
}

/// The one indexer the app uses for documents that arrive through the Hub, by
/// its own server or by sync, so `HUB_REINDEX_MAX_CONCURRENCY` covers both.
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
        Arc::new(QueuedReindexAdapter::new(
            container.core.background(),
            container.core.background().token().child_token(),
            container.hub_reindex_runner(),
        ))
    })
}

pub fn app_indexer_from_state(
    state: &HubState,
    controller: &HubHostController,
) -> Arc<dyn AdoptedDocumentIndexer> {
    controller.indexer_or_init(|| {
        Arc::new(QueuedReindexAdapter::new(
            &state.background,
            state.background.token().child_token(),
            state.reindex_runner(),
        ))
    })
}

/// Starts (or restarts) the optional in-app Memory Hub HTTP server from persisted
/// `hub_host_settings`. A server that is running already goes on as it was if it
/// cannot move to the saved address.
pub async fn start_in_app_host(
    state: &HubState,
    controller: &HubHostController,
) -> Result<HubHostStatusDto> {
    let guard = controller.lock_lifecycle().await;
    match start_with_saved_settings_locked(state, controller, &guard, true).await? {
        HostStartOutcome::Running(started) => {
            apply_later_changes_locked(state, controller, &guard, started, true).await
        }
        HostStartOutcome::Stopped(runtime, settings) => Ok(compose_host_status(runtime, settings)),
    }
}

/// Moves an already-running in-app server to a new bind address without
/// resurrecting a server that was concurrently stopped or switched to Spoke
/// mode. If the new address cannot bind, the previous listener stays up.
pub async fn move_in_app_host(
    state: &HubState,
    controller: &HubHostController,
) -> Result<HubHostStatusDto> {
    let guard = controller.lock_lifecycle().await;
    match start_with_saved_settings_locked(state, controller, &guard, false).await? {
        HostStartOutcome::Running(started) => {
            apply_later_changes_locked(state, controller, &guard, started, false).await
        }
        HostStartOutcome::Stopped(runtime, settings) => Ok(compose_host_status(runtime, settings)),
    }
}

/// Restarts the running server after a change to what it serves or to whom it
/// lets in. If that fails the server is stopped, since it would otherwise go on
/// serving by the settings that were just replaced. Respects a concurrent stop
/// or Spoke-mode switch instead of resurrecting the server.
pub async fn restart_in_app_host(
    state: &HubState,
    controller: &HubHostController,
) -> Result<HubHostStatusDto> {
    let guard = controller.lock_lifecycle().await;
    match restart_or_stop_locked(state, controller, &guard).await? {
        HostStartOutcome::Running(restarted) => {
            apply_later_changes_locked(state, controller, &guard, restarted, false).await
        }
        HostStartOutcome::Stopped(runtime, settings) => Ok(compose_host_status(runtime, settings)),
    }
}

/// Starts the in-app Memory Hub on app launch when `auto_start` is enabled and
/// this Sourcework is in Hub mode. Does not require `enabled` to have been left on
/// from the prior session, so manually stopping once does not permanently break
/// "Start automatically when Sourcework opens".
pub async fn maybe_auto_start_in_app_host(state: &HubState, controller: &HubHostController) {
    let host_cfg = match control_store::load_host_settings(&state.database).await {
        Ok(cfg) => cfg,
        Err(error) => {
            tracing::warn!(%error, "Could not load Memory Hub host settings for auto-start");
            return;
        }
    };
    if !host_cfg.auto_start {
        return;
    }
    match spoke_store::load_spoke_settings(&state.database).await {
        Ok(connection) if connection.role == SpokeRole::Spoke => {
            return;
        }
        Err(error) => {
            tracing::warn!(%error, "Could not load Memory Hub role for auto-start");
            return;
        }
        Ok(_) => {}
    }
    if let Err(error) = start_in_app_host(state, controller).await {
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
    state: &HubState,
    controller: &HubHostController,
    guard: &MutexGuard<'_, ()>,
    started: StartedHost,
    reject_spoke: bool,
) -> Result<HubHostStatusDto> {
    let (mut runtime, mut serving) = started;
    loop {
        let connection = spoke_store::load_spoke_settings(&state.database).await;
        if connection.is_ok_and(|c| c.role == SpokeRole::Spoke) {
            let stopped = controller.stop_with_guard(guard, UI_DRAIN).await;
            let _ = control_store::set_host_enabled(&state.database, false).await;
            let mut settings = control_store::load_host_settings(&state.database)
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
        let saved = control_store::load_host_settings(&state.database).await;
        if let Ok(saved) = saved {
            if !saved.enabled {
                let stopped = controller.stop_with_guard(guard, UI_DRAIN).await;
                return Ok(compose_host_status(stopped, saved));
            }
            if saved.exposes_the_same_as(&serving) {
                return Ok(compose_host_status(runtime, serving));
            }
        }
        match restart_or_stop_locked(state, controller, guard).await? {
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
    state: &HubState,
    controller: &HubHostController,
    guard: &MutexGuard<'_, ()>,
) -> Result<HostStartOutcome> {
    match start_with_saved_settings_locked(state, controller, guard, false).await {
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

/// Wires `mount_hub` against the live desktop [`HubState`] and serves it while
/// holding `controller.lock_lifecycle()`.
async fn start_with_saved_settings_locked(
    state: &HubState,
    controller: &HubHostController,
    guard: &MutexGuard<'_, ()>,
    force_enable: bool,
) -> Result<HostStartOutcome> {
    let connection = spoke_store::load_spoke_settings(&state.database).await?;
    let mut settings = control_store::load_host_settings(&state.database)
        .await
        .map_err(map_hub_err)?;
    if connection.role == SpokeRole::Spoke {
        let stopped = controller.stop_with_guard(guard, UI_DRAIN).await;
        if settings.enabled {
            let _ = control_store::set_host_enabled(&state.database, false).await;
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
    let data_dir = state.data_dir.clone();
    let instance_id = tokio::task::spawn_blocking(move || load_or_create_instance_id(&data_dir))
        .await
        .map_err(|err| {
            tracing::warn!(%err, "Memory Hub instance ID task failed");
            AppError::ForUser(
                "Could not load the local Memory Hub identity. Check permissions on the Sourcework \
                 data folder."
                    .into(),
            )
        })?
        .map_err(|err| {
            tracing::warn!(%err, "Failed to load or create Memory Hub instance ID");
            AppError::ForUser(
                "Could not load the local Memory Hub identity. Check permissions on the Sourcework \
                 data folder."
                    .into(),
            )
        })?;

    let mut security = OriginHostPolicy::loopback()
        .with_bind_ip(bind_addr.ip())
        .map_err(|err| {
            AppError::InvalidInput(format!(
                "Invalid bind address '{}': {err}",
                settings.bind_addr
            ))
        })?;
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
        &state.database,
        settings.default_vault_sensitivity,
    )
    .await
    .map_err(map_hub_err)?;

    let handle = state.mount_hub(HubConfig {
        instance_id,
        default_vault_sensitivity: settings.default_vault_sensitivity,
        security,
        settings: HubSettings::default(),
        staging: None,
        indexer: Some(app_indexer_from_state(state, controller)),
    });

    let runtime = controller
        .start_with_guard(guard, bind_addr, handle)
        .await?;
    if force_enable && !settings.enabled {
        control_store::set_host_enabled(&state.database, true)
            .await
            .map_err(map_hub_err)?;
        settings.enabled = true;
    }
    Ok(HostStartOutcome::Running((runtime, settings)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::common::migrated_database;
    use sourcework_core::application::ports::EmbeddingPort;
    use sourcework_runtime::persistence::Database;
    use std::path::Path;
    use std::time::Duration;

    /// Finds every text about the same thing.
    struct OneMeaning;

    #[async_trait::async_trait]
    impl EmbeddingPort for OneMeaning {
        async fn embed_single(&self, _: &str) -> Result<Vec<f32>> {
            Ok(vec![1.0, 0.0])
        }
        async fn embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
            Ok(texts.iter().map(|_| vec![1.0, 0.0]).collect())
        }
        fn dimension(&self) -> usize {
            2
        }
        fn model_identity(&self) -> String {
            "one-meaning".into()
        }
        async fn is_ready(&self) -> Result<bool> {
            Ok(true)
        }
    }

    async fn save_waiting(
        database: &Database,
        folder: &Path,
        id: &str,
        text: &str,
        came_through_a_hub: bool,
    ) {
        let path = folder.join(format!("{id}.txt"));
        std::fs::write(&path, text).unwrap();
        let mut tx = database.begin_write().await.unwrap();
        sqlx::query(
            "INSERT INTO documents (id, file_path, file_name, size_bytes, modified_at, checksum) \
             VALUES (?, ?, ?, ?, '2026-12-01T00:00:00Z', ?)",
        )
        .bind(id)
        .bind(path.to_str())
        .bind(format!("{id}.txt"))
        .bind(i64::try_from(text.len()).unwrap())
        .bind(sourcework_core::shared::hash::sha256_hex(text))
        .execute(&mut *tx)
        .await
        .unwrap();
        if came_through_a_hub {
            sqlx::query(
                "INSERT INTO document_provenance (document_id, instance_id, trust, observed_at) \
                 VALUES (?, 'hub', 'client', '2026-12-01T00:00:00Z')",
            )
            .bind(id)
            .execute(&mut *tx)
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
    }

    async fn doc_state(database: &Database, id: &str) -> (String, Option<String>) {
        let mut tx = database.begin_read().await.unwrap();
        sqlx::query_as("SELECT status, error_message FROM documents WHERE id = ?")
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn documents_left_waiting_when_the_app_quit_are_indexed_at_the_next_launch() {
        let data = tempfile::tempdir().unwrap();
        let connection = migrated_database(data.path().join("app.db")).await.unwrap();
        let database = connection.database();
        for (id, text, came_through_a_hub) in [
            ("readable", "Otters hold hands while they sleep.", true),
            ("blank", " \n", true),
            ("not-from-a-hub", "Something else's to index.", false),
        ] {
            save_waiting(database, data.path(), id, text, came_through_a_hub).await;
        }
        let container = Container::new(
            database.clone(),
            None,
            data.path().to_path_buf(),
            Arc::default(),
        )
        .await
        .unwrap();
        container
            .embedding_runtime()
            .get_or_load(|| async { Ok(Arc::new(OneMeaning) as Arc<dyn EmbeddingPort>) })
            .await
            .unwrap();

        let shutdown = CancellationToken::new();
        let instance = InstanceId::new("this-app").unwrap();
        register_desktop_hub_jobs(&container, instance, shutdown.clone(), None).await;

        let settled = tokio::time::timeout(Duration::from_secs(30), async {
            while doc_state(database, "readable").await.0 == "pending"
                || doc_state(database, "blank").await.0 == "pending"
            {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await;
        shutdown.cancel();

        assert_eq!(
            doc_state(database, "readable").await,
            ("indexed".to_owned(), None)
        );
        let (blank, reason) = doc_state(database, "blank").await;
        assert_eq!(blank, "failed");
        assert!(
            reason
                .as_deref()
                .is_some_and(|reason| reason.contains("no extractable text")),
            "{reason:?}"
        );
        assert_eq!(doc_state(database, "not-from-a-hub").await.0, "pending");
        assert!(settled.is_ok());
    }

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

        let hub_state = HubState::from_container(&container);
        maybe_auto_start_in_app_host(&hub_state, &controller).await;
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

        sourcework_hub_server::commands::host_spoke::hub_stop_host_impl(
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
        maybe_auto_start_in_app_host(&hub_state, &controller).await;
        assert_eq!(controller.status().await, HubHostRuntimeState::Stopped);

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
        maybe_auto_start_in_app_host(&hub_state, &controller).await;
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

        let hub_state = HubState::from_container(&container);
        let started = start_in_app_host(&hub_state, &controller).await.unwrap();
        assert_eq!(started.state, "running");
        assert!(started.enabled);

        sourcework_hub_server::commands::host_spoke::hub_stop_host_impl(
            container.database(),
            &controller,
        )
        .await
        .unwrap();
        assert_eq!(controller.status().await, HubHostRuntimeState::Stopped);

        let after_restart = restart_in_app_host(&hub_state, &controller).await.unwrap();
        assert_eq!(after_restart.state, "stopped");
        assert!(!after_restart.enabled);
        assert_eq!(controller.status().await, HubHostRuntimeState::Stopped);

        let after_move = move_in_app_host(&hub_state, &controller).await.unwrap();
        assert_eq!(after_move.state, "stopped");
        assert!(!after_move.enabled);
        assert_eq!(controller.status().await, HubHostRuntimeState::Stopped);

        let (start_res, stop_res) = tokio::join!(
            start_in_app_host(&hub_state, &controller),
            sourcework_hub_server::commands::host_spoke::hub_stop_host_impl(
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

        let hub_state = HubState::from_container(&container);
        let err = start_in_app_host(&hub_state, &controller)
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
