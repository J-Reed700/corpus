//! Headless composition helpers for `bin/sourcework-hub` and hub/spoke startup.
//!
//! Keeps `interfaces::di::Container` inside the composition root (`bootstrap/`)
//! so `bin/sourcework-hub` satisfies the `container-import` architecture rule.

use super::former_names::has_library;
use crate::features::hub::di::ContainerReindexAdapter;
use crate::features::hub::ingestor::{resume_indexing, AdoptedDocumentIndexer};
use crate::features::hub::memory_forwarding::{
    HubMemoryForwardJobHandler, HubMemoryForwardingService,
};
use crate::features::hub::pull_sync::HubPullSyncJobHandler;
use crate::features::hub::spoke_token;
use crate::features::hub::spoke_trigger::JobRuntimeSpokeTrigger;
use crate::features::hub::uplink::{
    EnvOrFileTokenProvider, HubUplinkJobHandler, SpokeTokenProvider,
};
use crate::features::hub::{mount_hub, HubConfig, HubHandle};
use crate::infrastructure::storage::content_addressed_storage::{
    ContentAddressedStorage, STALE_CAS_TMP_AGE,
};
use crate::interfaces::di::Container;
use sourcework_core::shared::error::{AppError, Result};
use sourcework_core::shared::fs::roots::{
    former::{self, FolderMove},
    APP_ID,
};
use sourcework_core::shared::persistence::Database;
use sourcework_hub::domain::InstanceId;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// The desktop app's data directory, which a Hub serves unless told otherwise.
///
/// On Windows the Hub used to keep a library of its own beside the web view's
/// storage, in the local folder. Whoever has one there chooses, so that a Hub
/// never starts serving another library than it did.
pub fn default_data_dir() -> Result<PathBuf> {
    let (Some(app), Some(local)) = (dirs::data_dir(), dirs::data_local_dir()) else {
        return Err(AppError::InvalidState(
            "Could not determine the default data directory; pass --data-dir".into(),
        ));
    };
    default_data_dir_in(app.join(APP_ID), &local.join(APP_ID), &former::id_folders())
}

fn default_data_dir_in(app: PathBuf, local: &Path, moves: &[FolderMove]) -> Result<PathBuf> {
    if local == app {
        return Ok(app);
    }
    let former = moves.iter().find(|folder| folder.to == local);
    for dir in former
        .map(|folder| folder.from.as_path())
        .into_iter()
        .chain([local])
    {
        if has_library(dir)? {
            return Err(AppError::InvalidState(format!(
                "This Hub has kept its library in {}, and the Sourcework app keeps its own in {}. \
                 Choose one: pass --data-dir \"{}\" for the Hub's, or --data-dir \"{}\" for the app's",
                dir.display(),
                app.display(),
                local.display(),
                app.display()
            )));
        }
    }
    Ok(app)
}

/// Whether `data_dir` is a folder the system names after the app's id: the
/// desktop app's data directory, or the local one a Hub used on Windows.
pub fn is_default_data_dir(data_dir: &Path) -> bool {
    [dirs::data_dir(), dirs::data_local_dir()]
        .into_iter()
        .flatten()
        .map(|base| base.join(APP_ID))
        .any(|default_dir| {
            data_dir == default_dir
                || matches!(
                    (
                        std::fs::canonicalize(data_dir),
                        std::fs::canonicalize(&default_dir),
                    ),
                    (Ok(a), Ok(b)) if a == b
                )
        })
}

/// Registers the durable `hub.uplink`, `hub.memory_forward`, and `hub.pull_sync`
/// job handlers on `container.jobs()` and installs [`JobRuntimeSpokeTrigger`].
///
/// Pulled documents are indexed by `indexer`, so a server in the same process
/// shares its limit; without one they get an indexer of their own. It is first
/// given the documents an earlier run saved but did not index.
pub async fn register_hub_uplink_job(
    container: &Container,
    instance_id: InstanceId,
    shutdown_token: CancellationToken,
    indexer: Option<Arc<dyn AdoptedDocumentIndexer>>,
) {
    // Nothing can save a token yet: no job is registered and no command served.
    if let Err(error) = spoke_token::clean_up(container.database(), container.core.data_dir()).await
    {
        tracing::warn!(%error, "Could not remove unused Hub token files");
    }
    let tokens: Arc<dyn SpokeTokenProvider> = Arc::new(EnvOrFileTokenProvider);
    let uplink_handler = Arc::new(HubUplinkJobHandler::new(
        container.database().clone(),
        instance_id.clone(),
        Arc::clone(&tokens),
    ));
    let memory_handler = Arc::new(HubMemoryForwardJobHandler::new(
        container.database().clone(),
        instance_id,
        Arc::clone(&tokens),
    ));
    let reindex_adapter = indexer.unwrap_or_else(|| {
        Arc::new(ContainerReindexAdapter::new(container, shutdown_token))
            as Arc<dyn AdoptedDocumentIndexer>
    });
    match resume_indexing(container.database(), reindex_adapter.as_ref()).await {
        Ok(0) => {}
        Ok(count) => {
            tracing::info!(count, "Indexing Hub documents an earlier run left waiting");
        }
        Err(error) => {
            tracing::warn!(%error, "Could not look for Hub documents left waiting to be indexed");
        }
    }
    let pull_sync_handler = Arc::new(
        HubPullSyncJobHandler::new(
            container.database().clone(),
            Arc::clone(container.indexing.content_storage()),
            container.core.data_dir().clone(),
            tokens,
        )
        .with_indexer(reindex_adapter),
    );
    let failures = container
        .jobs()
        .register_all(vec![
            uplink_handler.registration(),
            memory_handler.registration(),
            pull_sync_handler.registration(),
        ])
        .await;
    for failure in failures {
        tracing::warn!(
            kind = %failure.kind,
            error = %failure.error,
            "Failed to register Memory Hub job handler"
        );
    }
    let forwarding =
        HubMemoryForwardingService::new(container.database().clone(), Arc::clone(container.jobs()));
    if let Err(error) = forwarding.send_again().await {
        tracing::warn!(%error, "Could not queue unsent memory changes for the Hub again");
    }
    container.set_hub_spoke_trigger(Arc::new(JobRuntimeSpokeTrigger::new(
        container.database().clone(),
        Arc::clone(container.jobs()),
    )));
}

/// Builds a headless [`Container`] (no Tauri window), mounts the Memory Hub,
/// and registers the spoke job handlers bound to `HubHandle::shutdown_token`.
pub async fn mount_headless_hub(
    database: Database,
    data_dir: PathBuf,
    config: HubConfig,
) -> Result<HubHandle, String> {
    let container = Container::new(database, None, data_dir, Arc::default())
        .await
        .map_err(|err| format!("failed to build headless container: {err}"))?;
    // Documents stay in the vault and the watched folders, and the hub sends no
    // file from outside the folders it may read.
    if let Err(error) = container.refresh_allowed_roots().await {
        tracing::warn!(%error, "Could not read which folders the hub may send files from");
    }

    // Spokes that already synced learn that unfiled documents gained or lost
    // visibility only from this, so a server that cannot record it must not run.
    crate::features::hub::repository::manifest_repo::sync_default_vault_sensitivity(
        container.database(),
        config.default_vault_sensitivity,
    )
    .await
    .map_err(|err| format!("failed to record the level of unfiled documents: {err}"))?;
    let instance_id = config.instance_id.clone();
    let handle = mount_hub(&container, config);
    let shared_indexer = handle
        .reindex_adapter()
        .map(|adapter| adapter as Arc<dyn AdoptedDocumentIndexer>);
    register_hub_uplink_job(
        &container,
        instance_id,
        handle.shutdown_token.clone(),
        shared_indexer,
    )
    .await;

    // Reclaim orphaned `.tmp-*` CAS staging debris at startup and periodically
    // while headless hub runs (supervised via `container.core.background()` and
    // cancelled by `handle.shutdown_token` or background shutdown).
    match ContentAddressedStorage::new() {
        Ok(cas) => {
            let cas = Arc::new(cas);
            let background = Arc::clone(container.core.background());
            let bg_token = background.token();
            let shutdown = handle.shutdown_token.clone();
            background.spawn(async move {
                sweep_cas_tmp_once(&cas).await;
                let mut interval = tokio::time::interval_at(
                    tokio::time::Instant::now() + STALE_CAS_TMP_AGE,
                    STALE_CAS_TMP_AGE,
                );
                interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                loop {
                    tokio::select! {
                        () = shutdown.cancelled() => break,
                        () = bg_token.cancelled() => break,
                        _ = interval.tick() => sweep_cas_tmp_once(&cas).await,
                    }
                }
            });
        }
        Err(error) => {
            tracing::warn!(%error, "Skipped headless CAS staging temp sweep");
        }
    }

    Ok(handle)
}

async fn sweep_cas_tmp_once(cas: &ContentAddressedStorage) {
    match cas.sweep_stale_tmp_files(STALE_CAS_TMP_AGE).await {
        Ok(0) => {}
        Ok(count) => tracing::info!(count, "Swept stale CAS staging temp files"),
        Err(error) => tracing::warn!(%error, "Failed to sweep stale CAS staging temp files"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::common::migrated_database;
    use sourcework_core::application::ports::EmbeddingPort;
    use sourcework_core::shared::error::Result as AppResult;
    use std::time::Duration;

    /// Finds every text about the same thing.
    struct OneMeaning;

    #[async_trait::async_trait]
    impl EmbeddingPort for OneMeaning {
        async fn embed_single(&self, _: &str) -> AppResult<Vec<f32>> {
            Ok(vec![1.0, 0.0])
        }
        async fn embed_batch(&self, texts: &[String]) -> AppResult<Vec<Vec<f32>>> {
            Ok(texts.iter().map(|_| vec![1.0, 0.0]).collect())
        }
        fn dimension(&self) -> usize {
            2
        }
        fn model_identity(&self) -> String {
            "one-meaning".into()
        }
        async fn is_ready(&self) -> AppResult<bool> {
            Ok(true)
        }
    }

    /// A document saved to the library and not indexed.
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

    async fn state(database: &Database, id: &str) -> (String, Option<String>) {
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
        register_hub_uplink_job(&container, instance, shutdown.clone(), None).await;

        // Under the 60 seconds CI gives a test, so a failure says which
        // document is still waiting.
        let settled = tokio::time::timeout(Duration::from_secs(30), async {
            while state(database, "readable").await.0 == "pending"
                || state(database, "blank").await.0 == "pending"
            {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await;
        shutdown.cancel();

        assert_eq!(
            state(database, "readable").await,
            ("indexed".to_owned(), None)
        );
        // Tried once: no later launch reads a file that has no text.
        let (blank, reason) = state(database, "blank").await;
        assert_eq!(blank, "failed");
        assert!(
            reason
                .as_deref()
                .is_some_and(|reason| reason.contains("no extractable text")),
            "{reason:?}"
        );
        assert_eq!(state(database, "not-from-a-hub").await.0, "pending");
        assert!(settled.is_ok());
    }

    #[test]
    fn default_data_dir_matches_roaming_app_data_dir_and_rejects_former_id() {
        let Some(base) = dirs::data_dir() else {
            return;
        };
        assert!(is_default_data_dir(&base.join(APP_ID)));
        assert!(!is_default_data_dir(&base.join("tech.lattice.app")));
    }

    #[test]
    fn a_hub_with_a_library_of_its_own_asks_which_one_to_serve() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Roaming/new");
        let folder = FolderMove {
            from: dir.path().join("Local/old"),
            to: dir.path().join("Local/new"),
        };
        let chosen = || {
            default_data_dir_in(app.clone(), &folder.to, std::slice::from_ref(&folder))
                .map_err(|error| error.to_string())
        };
        std::fs::create_dir_all(&folder.to).unwrap();
        assert_eq!(chosen(), Ok(app.clone()));

        for (place, file) in [(&folder.from, "lattice.db"), (&folder.to, "sourcework.db")] {
            std::fs::create_dir_all(place).unwrap();
            std::fs::write(place.join(file), "").unwrap();
            let refusal = chosen().unwrap_err();
            for named in [place, &folder.to, &app] {
                assert!(refusal.contains(&named.display().to_string()), "{refusal}");
            }
            std::fs::remove_file(place.join(file)).unwrap();
        }

        std::fs::write(folder.to.join("sourcework.db"), "").unwrap();
        assert_eq!(
            default_data_dir_in(folder.to.clone(), &folder.to, &[]).unwrap(),
            folder.to
        );
    }
}
