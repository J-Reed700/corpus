//! Slim headless composition root for `bin/sourcework-hub` and shared spoke
//! job registration.
//!
//! Unlike the desktop app's `Container`, [`mount_headless_hub`] wires ONLY
//! `Database`, `ContentAddressedStorage`, `AllowedRootsPolicy`, `JobRuntime`,
//! `BackgroundTasks`, `sourcework-hub`, and `sourcework-mcp` — never
//! constructing Tauri, WebView, `VaultWriter`, `VaultWatcher`,
//! `WatchedFolders`, `KokoroSpeech`, `GitReviewService`, or LLM sidecars.

use crate::blob_reader::{AllowedPathPolicy, AllowedRootsPolicy};
use crate::ingestor::{resume_indexing, AdoptedDocumentIndexer};
use crate::memory_forwarding::{HubMemoryForwardJobHandler, HubMemoryForwardingService};
use crate::mount::{mount_hub, HubConfig, HubHandle, HubMountDeps};
use crate::pull_sync::HubPullSyncJobHandler;
use crate::repository::manifest_repo;
use crate::spoke_token;
use crate::spoke_trigger::JobRuntimeSpokeTrigger;
use crate::uplink::{EnvOrFileTokenProvider, HubUplinkJobHandler, SpokeTokenProvider};
use async_trait::async_trait;
use sourcework_core::application::contracts::search::{
    fuse_scored, BranchKind, FusionStrategy, QueryBranches, RankedBranch, RerankOptions, Reranked,
    ScoredBranch, ScoredEntry, SearchModeDto, SearchRequestDto, SearchResponseDto, SearchResultDto,
    SearchResultRecord,
};
use sourcework_core::application::ports::hybrid_search::{HybridSearchFactory, HybridSearchTrait};
use sourcework_core::application::ports::vector_search_port::VectorIndexEntry;
use sourcework_core::application::ports::{
    DenyFilteredVectorSearch, EmbeddingPort, NamedBlobAdoption, TextSearchPort,
    UnavailableEmbedding, VectorSearchPort,
};
use sourcework_core::shared::constants::DEFAULT_RRF_K;
use sourcework_core::shared::error::{AppError, Result};
use sourcework_core::shared::fs::roots::{
    former::{self, FolderMove},
    APP_ID,
};
use sourcework_core::shared::runtime::background::BackgroundTasks;
use sourcework_hub::domain::InstanceId;
use sourcework_runtime::jobs::JobRuntime;
use sourcework_runtime::persistence::Database;
use sourcework_store::cas::{ContentAddressedStorage, STALE_CAS_TMP_AGE};
use sourcework_store::former_names::has_library;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const HEADLESS_BRANCH_DEPTH: usize = 3;
const HEADLESS_VECTOR_FLOOR: f32 = 0.15;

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
/// When `indexer` is supplied, pulled documents are handed to it and any
/// Hub documents left waiting from an earlier run are resumed immediately.
pub async fn register_hub_spoke_jobs(
    deps: HubSpokeJobDeps,
    instance_id: InstanceId,
    indexer: Option<Arc<dyn AdoptedDocumentIndexer>>,
) -> Arc<JobRuntimeSpokeTrigger> {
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

    let mut pull_sync_handler = HubPullSyncJobHandler::new(
        deps.database.clone(),
        deps.content_storage,
        deps.data_dir,
        tokens,
    );
    if let Some(indexer) = indexer {
        match resume_indexing(&deps.database, indexer.as_ref()).await {
            Ok(0) => {}
            Ok(count) => {
                tracing::info!(count, "Indexing Hub documents an earlier run left waiting");
            }
            Err(error) => {
                tracing::warn!(
                    %error,
                    "Could not look for Hub documents left waiting to be indexed"
                );
            }
        }
        pull_sync_handler = pull_sync_handler.with_indexer(indexer);
    }

    let failures = deps
        .jobs
        .register_all(vec![
            uplink_handler.registration(),
            memory_handler.registration(),
            Arc::new(pull_sync_handler).registration(),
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

/// Mounts the Memory Hub using a slim Tauri-free headless composition root
/// (Database + CAS + AllowedRootsPolicy + JobRuntime + BackgroundTasks +
/// `sourcework-hub` + `sourcework-mcp`), without constructing the desktop
/// `Container` or any desktop workers.
pub async fn mount_headless_hub(
    database: Database,
    data_dir: PathBuf,
    config: HubConfig,
) -> std::result::Result<HubHandle, String> {
    let background = Arc::new(BackgroundTasks::default());
    let jobs = JobRuntime::new(database.clone());

    let cas = Arc::new(
        ContentAddressedStorage::new()
            .map_err(|err| format!("failed to initialize content-addressed storage: {err}"))?,
    );
    let content_storage: Arc<dyn NamedBlobAdoption> = Arc::<ContentAddressedStorage>::clone(&cas);

    let library_root = ContentAddressedStorage::default_library_root()
        .map_err(|err| format!("failed to resolve library root: {err}"))?;
    let file_access: Arc<dyn AllowedPathPolicy> =
        Arc::new(AllowedRootsPolicy::from_data_dir(&data_dir, library_root).await);

    // Spokes that already synced learn that unfiled documents gained or lost
    // visibility only from this, so a server that cannot record it must not run.
    manifest_repo::sync_default_vault_sensitivity(&database, config.default_vault_sensitivity)
        .await
        .map_err(|err| format!("failed to record the level of unfiled documents: {err}"))?;

    let instance_id = config.instance_id.clone();
    let custom_indexer = config.indexer.clone();
    let deps = HubMountDeps {
        database: database.clone(),
        data_dir: data_dir.clone(),
        vector_search: Arc::new(HeadlessEmptyVectorSearch),
        embedder: Arc::new(UnavailableEmbedding::not_installed()),
        hybrid_factory: Arc::new(HeadlessHybridSearchFactory),
        content_storage: Arc::clone(&content_storage),
        file_access,
        default_reindex: None,
    };
    let handle = mount_hub(deps, config);

    let _trigger = register_hub_spoke_jobs(
        HubSpokeJobDeps {
            database,
            data_dir,
            content_storage,
            jobs: Arc::clone(&jobs),
        },
        instance_id,
        custom_indexer,
    )
    .await;

    // Reclaim orphaned `.tmp-*` CAS staging debris at startup and periodically
    // while headless hub runs (supervised via `background` and cancelled by
    // `handle.shutdown_token` or background shutdown).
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

    Ok(handle.with_headless_runtime(background, jobs))
}

async fn sweep_cas_tmp_once(cas: &ContentAddressedStorage) {
    match cas.sweep_stale_tmp_files(STALE_CAS_TMP_AGE).await {
        Ok(0) => {}
        Ok(count) => tracing::info!(count, "Swept stale CAS staging temp files"),
        Err(error) => tracing::warn!(%error, "Failed to sweep stale CAS staging temp files"),
    }
}

/// Read-only empty vector store used in headless mode where no local embedding
/// sidecar is loaded; lexical FTS5 search still serves queries and surfaces
/// `Degradation::EmbeddingsUnavailable`.
struct HeadlessEmptyVectorSearch;

impl VectorSearchPort for HeadlessEmptyVectorSearch {
    fn search(
        &self,
        _query_embedding: &[f32],
        _top_k: usize,
        _threshold: f32,
    ) -> Result<Vec<SearchResultRecord>> {
        Ok(Vec::new())
    }

    fn search_scoped(
        &self,
        _query_embedding: &[f32],
        _top_k: usize,
        _threshold: f32,
        _allowed_document_ids: Option<&HashSet<String>>,
    ) -> Result<Vec<SearchResultRecord>> {
        Ok(Vec::new())
    }

    fn add_embedding(&self, _id: String, _embedding: Vec<f32>) -> Result<()> {
        Err(AppError::InternalError(
            "HeadlessEmptyVectorSearch is read-only".into(),
        ))
    }

    fn publish_embeddings(&self, _entries: Vec<VectorIndexEntry>) -> Result<()> {
        Err(AppError::InternalError(
            "HeadlessEmptyVectorSearch is read-only".into(),
        ))
    }

    fn remove_embedding(&self, _id: &str) -> Result<()> {
        Err(AppError::InternalError(
            "HeadlessEmptyVectorSearch is read-only".into(),
        ))
    }

    fn clear(&self) -> Result<()> {
        Err(AppError::InternalError(
            "HeadlessEmptyVectorSearch is read-only".into(),
        ))
    }

    fn count(&self) -> usize {
        0
    }

    fn dimension(&self) -> usize {
        0
    }
}

impl DenyFilteredVectorSearch for HeadlessEmptyVectorSearch {
    fn search_excluded(
        &self,
        _query_embedding: &[f32],
        _top_k: usize,
        _threshold: f32,
        _excluded_document_ids: &HashSet<String>,
    ) -> Result<Vec<SearchResultRecord>> {
        Ok(Vec::new())
    }
}

/// Lightweight [`HybridSearchFactory`] over core's [`fuse_scored`] so the
/// headless hub binary never links `sourcework-chat`.
#[derive(Debug, Default, Clone, Copy)]
pub struct HeadlessHybridSearchFactory;

impl HybridSearchFactory for HeadlessHybridSearchFactory {
    fn hybrid(
        &self,
        embedder: Arc<dyn EmbeddingPort>,
        vectors: Arc<dyn VectorSearchPort>,
        text: Arc<dyn TextSearchPort>,
    ) -> Arc<dyn HybridSearchTrait> {
        Arc::new(HeadlessHybridSearch {
            embedder,
            vectors,
            text,
        })
    }
}

struct HeadlessHybridSearch {
    embedder: Arc<dyn EmbeddingPort>,
    vectors: Arc<dyn VectorSearchPort>,
    text: Arc<dyn TextSearchPort>,
}

fn record_to_dto(record: SearchResultRecord) -> SearchResultDto {
    let document_id = (!record.chunk_id.is_empty()).then(|| record.doc_id.clone());
    let id = if record.chunk_id.is_empty() {
        record.doc_id
    } else {
        record.chunk_id
    };
    let score = if record.score.is_finite() {
        record.score
    } else {
        0.0
    };
    SearchResultDto {
        id,
        title: String::new(),
        content: record.content,
        score,
        path: None,
        document_id,
        position: None,
        vector_score: None,
        bm25_score: None,
        vector_rank: None,
        bm25_rank: None,
        metadata: HashMap::new(),
    }
}

fn normalize_weights(vector_weight: f32, bm25_weight: f32) -> (f32, f32) {
    let v = vector_weight.max(0.0);
    let b = bm25_weight.max(0.0);
    let total = v + b;
    if total > 0.0 {
        (v / total, b / total)
    } else {
        (0.5, 0.5)
    }
}

fn fuse_branches(
    branches: Vec<RankedBranch>,
    limit: usize,
    strategy: FusionStrategy,
) -> Vec<SearchResultDto> {
    let mut payloads: HashMap<String, SearchResultDto> = HashMap::new();
    let mut scored_branches = Vec::with_capacity(branches.len());

    for branch in branches {
        let mut entries = Vec::with_capacity(branch.results.len());
        for dto in branch.results {
            entries.push(ScoredEntry {
                id: dto.id.clone(),
                score: dto.score,
            });
            payloads.entry(dto.id.clone()).or_insert(dto);
        }
        scored_branches.push(ScoredBranch {
            weight: branch.weight,
            theoretical_min: branch.score_floor,
            entries,
        });
    }

    let fused = fuse_scored(strategy, scored_branches);
    let mut out = Vec::with_capacity(fused.len().min(limit));
    for item in fused.into_iter().take(limit) {
        if let Some(mut dto) = payloads.remove(&item.id) {
            dto.score = item.score;
            out.push(dto);
        }
    }
    out
}

#[async_trait]
impl HybridSearchTrait for HeadlessHybridSearch {
    async fn execute_scoped(
        &self,
        request: SearchRequestDto,
        space_id: Option<&str>,
        allowed_document_ids: Option<&HashSet<String>>,
    ) -> Result<SearchResponseDto> {
        let start = std::time::Instant::now();
        let limit = request.limit.unwrap_or(10);
        let elapsed_ms = || u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);

        match request.mode {
            SearchModeDto::BM25 => {
                let records = self
                    .text
                    .search_scoped(&request.query, limit, space_id, allowed_document_ids)
                    .await?;
                let results: Vec<SearchResultDto> =
                    records.into_iter().map(record_to_dto).collect();
                Ok(SearchResponseDto {
                    total: results.len(),
                    results,
                    query_time_ms: elapsed_ms(),
                })
            }
            SearchModeDto::Vector => {
                let threshold = request.threshold.unwrap_or(0.5);
                let embedding = self.embedder.embed_query(&request.query).await?;
                let vectors = Arc::clone(&self.vectors);
                let allowed = allowed_document_ids.cloned();
                let records = tokio::task::spawn_blocking(move || {
                    vectors.search_scoped(&embedding, limit, threshold, allowed.as_ref())
                })
                .await
                .map_err(|err| AppError::InternalError(format!("Vector search failed: {err}")))??;
                let results: Vec<SearchResultDto> =
                    records.into_iter().map(record_to_dto).collect();
                Ok(SearchResponseDto {
                    total: results.len(),
                    results,
                    query_time_ms: elapsed_ms(),
                })
            }
            SearchModeDto::Hybrid {
                vector_weight,
                bm25_weight,
            } => {
                let query = self
                    .search_branches(
                        &request.query,
                        space_id,
                        allowed_document_ids,
                        limit,
                        vector_weight,
                        bm25_weight,
                    )
                    .await;
                if query.answered == 0 {
                    return Err(AppError::ServiceNotAvailable(
                        "Document search failed in both vector and keyword retrieval".into(),
                    ));
                }
                let results = self.fuse(query.branches, limit);
                Ok(SearchResponseDto {
                    total: results.len(),
                    results,
                    query_time_ms: elapsed_ms(),
                })
            }
        }
    }

    async fn search_branches(
        &self,
        query: &str,
        space_id: Option<&str>,
        allowed_document_ids: Option<&HashSet<String>>,
        limit: usize,
        vector_weight: f32,
        bm25_weight: f32,
    ) -> QueryBranches {
        let depth = limit.saturating_mul(HEADLESS_BRANCH_DEPTH);
        let (vec_weight, lex_weight) = normalize_weights(vector_weight, bm25_weight);

        let vector_fut = async {
            let embedding = self.embedder.embed_query(query).await?;
            let vectors = Arc::clone(&self.vectors);
            let allowed = allowed_document_ids.cloned();
            tokio::task::spawn_blocking(move || {
                vectors.search_scoped(&embedding, depth, HEADLESS_VECTOR_FLOOR, allowed.as_ref())
            })
            .await
            .map_err(|err| AppError::InternalError(format!("Vector search failed: {err}")))?
        };
        let lexical_fut = self
            .text
            .search_scoped(query, depth, space_id, allowed_document_ids);

        let (vector, lexical) = tokio::join!(vector_fut, lexical_fut);

        let mut branches = QueryBranches::default();
        for (kind, weight, score_floor, outcome) in [
            (
                BranchKind::Vector,
                vec_weight,
                HEADLESS_VECTOR_FLOOR,
                vector,
            ),
            (BranchKind::Lexical, lex_weight, 0.0, lexical),
        ] {
            match outcome {
                Ok(records) => {
                    branches.answered += 1;
                    branches.branches.push(RankedBranch {
                        kind,
                        weight,
                        score_floor,
                        results: records.into_iter().map(record_to_dto).collect(),
                    });
                }
                Err(error) => {
                    tracing::debug!(branch = ?kind, %error, "Headless hub search branch skipped");
                }
            }
        }
        branches
    }

    fn fuse(&self, branches: Vec<RankedBranch>, limit: usize) -> Vec<SearchResultDto> {
        fuse_branches(branches, limit, FusionStrategy::default())
    }

    fn fuse_ranked(&self, branches: Vec<RankedBranch>, limit: usize) -> Vec<SearchResultDto> {
        fuse_branches(
            branches,
            limit,
            FusionStrategy::ReciprocalRank { k: DEFAULT_RRF_K },
        )
    }

    async fn rerank(&self, response: SearchResponseDto, _options: &RerankOptions) -> Reranked {
        Reranked {
            response,
            applied: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use parking_lot::Mutex;
    use sourcework_hub::domain::{
        ClientId, Degradation, Grant, PassageQuery, Principal, Sensitivity, VaultSelector,
    };
    use sourcework_runtime::testing::sqlite::migrated_in_memory;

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
    async fn mount_headless_hub_serves_lexical_search_and_shuts_down_cleanly() {
        let pool = migrated_in_memory().await.unwrap();
        let db = Database::new(pool.clone());
        let data = tempfile::tempdir().unwrap();

        sqlx::query(
            "INSERT INTO documents (id, file_path, file_name, size_bytes, modified_at, checksum, status) \
             VALUES ('doc-1', '/vault/otters.txt', 'otters.txt', 42, '2026-12-01T00:00:00Z', 'sum-1', 'indexed')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO text_chunks (id, document_id, content, chunk_index) \
             VALUES ('chunk-1', 'doc-1', 'Otters hold hands while they sleep.', 0)",
        )
        .execute(&pool)
        .await
        .unwrap();

        let config = HubConfig {
            instance_id: InstanceId::new("headless-test").unwrap(),
            default_vault_sensitivity: Sensitivity::Personal,
            ..HubConfig::default()
        };
        let handle = mount_headless_hub(db, data.path().to_path_buf(), config)
            .await
            .unwrap();

        let principal = Principal::from_authenticated(
            ClientId::new("owner-cli").unwrap(),
            Grant::owner_default(),
        );
        let page = handle
            .hub
            .search(
                &principal,
                PassageQuery::new("otters", VaultSelector::all()).with_limit(10),
            )
            .await
            .unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].document.id, "doc-1");
        assert_eq!(page.degraded, Some(Degradation::EmbeddingsUnavailable));

        handle.shutdown().await;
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
            Some(Arc::clone(&indexer) as Arc<dyn AdoptedDocumentIndexer>),
        )
        .await;

        assert_eq!(*indexer.queued.lock(), vec!["hub-doc".to_owned()]);
        jobs.close();
        jobs.drain().await;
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
