//! Registers the durable jobs that send to and pull from a Hub. Sourcework
//! Desktop and the headless `sourcework-hub` share it.

use crate::ingestor::{resume_indexing, AdoptedDocumentIndexer};
use crate::memory_forwarding::{HubMemoryForwardJobHandler, HubMemoryForwardingService};
use crate::pull_sync::HubPullSyncJobHandler;
use crate::spoke_token;
use crate::spoke_trigger::JobRuntimeSpokeTrigger;
use crate::uplink::{EnvOrFileTokenProvider, HubUplinkJobHandler, SpokeTokenProvider};
use sourcework_core::application::ports::NamedBlobAdoption;
use sourcework_hub::domain::InstanceId;
use sourcework_runtime::jobs::JobRuntime;
use sourcework_runtime::persistence::Database;
use std::path::PathBuf;
use std::sync::Arc;

/// Narrow handles required to register the durable `hub.uplink`,
/// `hub.memory_forward`, and `hub.pull_sync` job handlers.
pub struct HubSpokeJobDeps {
    pub database: Database,
    pub data_dir: PathBuf,
    pub content_storage: Arc<dyn NamedBlobAdoption>,
    pub jobs: Arc<JobRuntime>,
}

/// Registers the durable `hub.uplink`, `hub.memory_forward`, and `hub.pull_sync`
/// job handlers on `deps.jobs` and returns a [`JobRuntimeSpokeTrigger`].
///
/// Pulled documents are handed to `indexer`, which is first given the ones an
/// earlier run saved but did not index.
pub async fn register_hub_spoke_jobs(
    deps: HubSpokeJobDeps,
    instance_id: InstanceId,
    indexer: Arc<dyn AdoptedDocumentIndexer>,
) -> Arc<JobRuntimeSpokeTrigger> {
    // Nothing can save a token yet: no job is registered and no command served.
    if let Err(error) = spoke_token::clean_up(&deps.database, &deps.data_dir).await {
        tracing::warn!(%error, "Could not remove unused Hub token files");
    }
    let tokens: Arc<dyn SpokeTokenProvider> = Arc::new(EnvOrFileTokenProvider);
    let uplink_handler = Arc::new(HubUplinkJobHandler::new(
        deps.database.clone(),
        instance_id.clone(),
        Arc::clone(&tokens),
    ));
    let memory_handler = Arc::new(HubMemoryForwardJobHandler::new(
        deps.database.clone(),
        instance_id,
        Arc::clone(&tokens),
    ));

    match resume_indexing(&deps.database, indexer.as_ref()).await {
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
            deps.database.clone(),
            deps.content_storage,
            deps.data_dir,
            tokens,
        )
        .with_indexer(indexer),
    );

    let failures = deps
        .jobs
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
    let forwarding = HubMemoryForwardingService::new(deps.database.clone(), Arc::clone(&deps.jobs));
    if let Err(error) = forwarding.send_again().await {
        tracing::warn!(%error, "Could not queue unsent memory changes for the Hub again");
    }
    Arc::new(JobRuntimeSpokeTrigger::new(deps.database, deps.jobs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use parking_lot::Mutex;
    use sourcework_runtime::testing::sqlite::migrated_in_memory;
    use sourcework_store::cas::ContentAddressedStorage;
    use std::path::Path;

    struct RecordingIndexer {
        queued: Mutex<Vec<String>>,
    }

    impl RecordingIndexer {
        fn new() -> Self {
            Self {
                queued: Mutex::new(Vec::new()),
            }
        }
    }

    #[async_trait]
    impl AdoptedDocumentIndexer for RecordingIndexer {
        async fn queue_indexing(
            &self,
            document_id: &str,
            _library_path: &Path,
            _target_vault: Option<&str>,
        ) -> bool {
            self.queued.lock().push(document_id.to_owned());
            true
        }
    }

    #[tokio::test]
    async fn register_hub_spoke_jobs_resumes_waiting_hub_documents_only() {
        let pool = migrated_in_memory().await.unwrap();
        let db = Database::new(pool.clone());
        let data = tempfile::tempdir().unwrap();

        for (id, from_hub) in [("hub-doc", true), ("local-doc", false)] {
            sqlx::query(
                "INSERT INTO documents (id, file_path, file_name, size_bytes, modified_at, checksum, status) \
                 VALUES (?, ?, ?, 10, '2026-12-01T00:00:00Z', ?, 'pending')",
            )
            .bind(id)
            .bind(data.path().join(format!("{id}.txt")).to_string_lossy().as_ref())
            .bind(format!("{id}.txt"))
            .bind(format!("sum-{id}"))
            .execute(&pool)
            .await
            .unwrap();
            if from_hub {
                sqlx::query(
                    "INSERT INTO document_provenance (document_id, instance_id, trust, observed_at) \
                     VALUES (?, 'remote-hub', 'client', '2026-12-01T00:00:00Z')",
                )
                .bind(id)
                .execute(&pool)
                .await
                .unwrap();
            }
        }

        let cas: Arc<dyn NamedBlobAdoption> =
            Arc::new(ContentAddressedStorage::with_root(data.path().join("cas")));
        let jobs = JobRuntime::new(db.clone());
        let indexer = Arc::new(RecordingIndexer::new());
        let _trigger = register_hub_spoke_jobs(
            HubSpokeJobDeps {
                database: db,
                data_dir: data.path().to_path_buf(),
                content_storage: cas,
                jobs: Arc::clone(&jobs),
            },
            InstanceId::new("spoke-test").unwrap(),
            Arc::clone(&indexer) as Arc<dyn AdoptedDocumentIndexer>,
        )
        .await;

        assert_eq!(*indexer.queued.lock(), vec!["hub-doc".to_owned()]);
        jobs.close();
        jobs.drain().await;
    }
}
