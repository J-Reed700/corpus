//! Search feature dependency injection.
//!
//! Owns the shared USearch vector index (referenced by IndexingModule
//! too — the composition root passes `vector_search` across).

use std::sync::Arc;

use sourcework_runtime::persistence::Database;

use crate::features::search::engine::bm25::BM25Search;
use crate::features::search::engine::llama_reranker::{LlamaReranker, RerankServerStarter};
use crate::features::search::engine::text_search::SqliteTextSearch;
use crate::features::search::enrichment_service::SearchEnrichmentService;
use crate::features::search::trait_def::SearchEnrichmentServiceTrait;
use crate::features::search::use_cases::{HybridSearchUseCase, SemanticSearchUseCase};
use crate::infrastructure::persistence::repositories::DocumentRepositoryImpl;
use crate::infrastructure::vector_index::{USearchVectorIndex, VectorIndexCompression};
use crate::interfaces::di::Container;
use sourcework_core::application::ports::{
    BM25SearchTrait, ChunkRepositoryPort, DocumentMetadataMutationPort, DocumentRepository,
    EmbeddingPort, SearchServiceTrait, SettingsRepositoryPort, TextSearchPort, VectorSearchPort,
};
use sourcework_core::domain::models::embedding_defaults::DEFAULT_EMBEDDING_DIM;
use sourcework_core::shared::error::{AppError, Result};
use sourcework_core::shared::runtime::background::BackgroundTasks;

#[derive(Clone)]
pub struct SearchDi {
    pub runtime_index: Arc<super::engine::vector_search::runtime_index::RuntimeVectorIndex>,
    pub semantic_search_use_case: Arc<SemanticSearchUseCase>,
    pub hybrid_search_use_case: Arc<HybridSearchUseCase>,
    /// The hybrid search's reranker, which tools may point at another server.
    pub reranker: Arc<LlamaReranker>,

    // Services
    pub search_service: Arc<dyn SearchServiceTrait>,
    pub bm25_search: Arc<dyn BM25SearchTrait>,
    pub search_enrichment_service: Arc<dyn SearchEnrichmentServiceTrait>,

    // Ports (exported so IndexingModule can write to the same USearch index)
    pub vector_search: Arc<dyn VectorSearchPort>,
    pub document_repo: Arc<dyn DocumentRepository>,
    pub document_metadata_mutator: Arc<dyn DocumentMetadataMutationPort>,
}

impl SearchDi {
    pub(crate) fn runtime_index(
        &self,
    ) -> Arc<super::engine::vector_search::runtime_index::RuntimeVectorIndex> {
        Arc::clone(&self.runtime_index)
    }

    pub fn embedding_identity(&self) -> Option<String> {
        self.runtime_index.identity()
    }

    /// Factory constructing the library's hybrid search orchestrator over
    /// caller-supplied scoped stores without exposing `features::search`.
    pub fn hybrid_search_factory(
        &self,
    ) -> Arc<dyn sourcework_core::application::ports::hybrid_search::HybridSearchFactory> {
        Arc::new(crate::features::search::trait_def::HybridSearchUseCaseFactory)
    }

    /// Writes the vector index and its manifest. `None` before a model is
    /// active. Shutdown uses it so the coalesced saves are not lost.
    pub fn index_persistence(
        &self,
    ) -> Option<Arc<crate::features::search::engine::vector_search::IndexPersistence>> {
        self.runtime_index.persistence()
    }

    /// Wait for the startup vector index to finish loading, or return why it
    /// could not load.
    pub async fn wait_for_vector_index(&self) -> Result<()> {
        self.runtime_index.wait_until_ready().await
    }
}

/// Opens the active embedding model for the backfill. It runs at most once,
/// and only when the index is missing vectors.
pub type BackfillModelLoader = Box<
    dyn FnOnce() -> std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<Box<dyn EmbeddingPort>>> + Send>,
        > + Send,
>;

/// The vector space the index opens for. The composition root resolves it
/// from the active embedding model.
pub struct VectorSpace {
    /// The identity of the persisted vectors. `None` means there is no usable
    /// local model: nothing active, a remote model, missing files, or a row
    /// without a recorded artifact identity.
    pub identity: Option<String>,
    /// Opens the active model for the backfill. Present whenever `identity` is.
    pub backfill_model: Option<BackfillModelLoader>,
    /// The active model's id, which decides how its vectors may be compressed.
    pub model_id: Option<String>,
    /// The width in the active model's header. `None` when it can't be read.
    pub dimension: Option<usize>,
}

/// Configuration and dependencies required to construct [`SearchDi`].
pub struct SearchBuildConfig {
    pub database: Database,
    pub usearch_index_path: std::path::PathBuf,
    pub models_path: std::path::PathBuf,
    pub embedding: Arc<dyn EmbeddingPort>,
    pub compression: VectorIndexCompression,
    pub settings_repo: Arc<dyn SettingsRepositoryPort>,
    pub vector_space: VectorSpace,
    pub rerank_starter: Arc<dyn RerankServerStarter>,
    pub background: Arc<BackgroundTasks>,
}

/// Open the vector index for `config.vector_space` with an explicit storage
/// configuration, and build the search services over it.
///
/// See [`VectorIndexCompression`] for what the non-default configurations cost
/// and buy. Turning compression on for an existing vault is safe: the index
/// path and the persisted sidecar both carry the configuration, so the old
/// index is left untouched on disk and a fresh one is rebuilt from the
/// f32 vectors SQLite already holds.
pub async fn build_with_compression(config: SearchBuildConfig) -> Result<SearchDi> {
    let SearchBuildConfig {
        database,
        usearch_index_path,
        models_path,
        embedding,
        compression,
        settings_repo,
        vector_space,
        rerank_starter,
        background,
    } = config;
    let VectorSpace {
        identity,
        backfill_model,
        model_id,
        dimension,
    } = vector_space;
    // Every vector space has its own index files. A model switch cannot wipe its
    // predecessor — and neither can a compression switch, which reshapes the
    // stored vectors just as completely as a model change does. The compression
    // layout therefore joins the model identity in the generation key, so
    // toggling it rebuilds into its own files instead of mixing two vector
    // spaces in one index. `None` contributes no suffix, so existing vaults keep
    // their current filenames byte for byte.
    let generation = super::engine::vector_search::runtime_index::generation_name(
        identity.as_deref(),
        &compression,
    );
    // A backup restore leaves this marker because archives carry no vectors.
    let reembed_marker = usearch_index_path
        .parent()
        .map(|dir| dir.join(sourcework_core::shared::constants::REEMBED_MARKER_FILE));
    let usearch_index_path =
        usearch_index_path.with_file_name(format!("usearch-{}.usearch", generation));
    // Models vary in output dimension. The active model's true dimension
    // comes from its GGUF header, read by the composition root before this
    // point. If the active model is unset (or its header can't be read), fall
    // back to the persisted index dimension — that way we keep an existing
    // index intact until a model load actually proves its dimension.
    let dimension = dimension
        .or_else(|| crate::infrastructure::vector_index::read_dimension(&usearch_index_path))
        .unwrap_or(DEFAULT_EMBEDDING_DIM);

    // Boot immediately with a lightweight empty in-memory placeholder behind
    // `RuntimeVectorIndex` so lexical/BM25 search and the UI window become
    // ready without waiting on HNSW disk I/O, manifest verification, or
    // embedding backfill. The supervised background task below promotes the
    // handle to full hybrid search as soon as the persisted graph is verified.
    let placeholder = Arc::new(
        USearchVectorIndex::with_compression(dimension, None, compression.clone())
            .map_err(|e| {
                AppError::InternalError(format!("Failed to initialize USearch placeholder: {}", e))
            })?
            .with_coalesced_saves(),
    );

    let runtime_index = Arc::new(
        super::engine::vector_search::runtime_index::RuntimeVectorIndex::new_deferred(
            placeholder,
            identity.clone(),
            usearch_index_path.clone(),
            compression,
            database.clone(),
            Arc::clone(&background),
        )
        .with_settings_repo(settings_repo)
        .with_model_id(model_id),
    );

    if let Some(startup_identity) = identity {
        let bg_runtime = Arc::clone(&runtime_index);
        let bg_db = database.clone();
        let bg_path = usearch_index_path.clone();
        let bg_marker = reembed_marker.clone();
        let bg_cancel = background.token();
        let bg_generation = generation.clone();
        let spawned = background.spawn(async move {
            if bg_cancel.is_cancelled() {
                bg_runtime.mark_startup_failed("vector index startup was cancelled");
                return;
            }
            let loaded_count = match bg_runtime
                .load_startup_generation(startup_identity.clone(), dimension, bg_path.clone())
                .await
            {
                Ok(Some(count)) => count,
                Ok(None) => return,
                Err(error) => {
                    tracing::warn!(
                        %error,
                        path = %bg_path.display(),
                        "Background vector index startup failed; lexical/BM25 search remains available"
                    );
                    return;
                }
            };

            // Reclaim superseded generation artifacts once the active
            // generation has been loaded and verified on disk.
            if let Some(data_dir) = bg_path.parent() {
                let active_stem = format!("usearch-{bg_generation}");
                let data_dir = data_dir.to_path_buf();
                let _ = tokio::task::spawn_blocking(move || {
                    super::engine::vector_search::runtime_index::gc_superseded_vector_indexes(
                        &data_dir,
                        "usearch-",
                        &active_stem,
                        std::time::Duration::from_secs(24 * 60 * 60),
                    )
                })
                .await;
            }

            if bg_cancel.is_cancelled() {
                return;
            }

            let mut final_count = loaded_count;
            let total: i64 = match crate::infrastructure::persistence::repositories::embedding::generation::count_chunks_with_content(&bg_db).await {
                Ok(total) => total,
                Err(error) => {
                    tracing::warn!(
                        %error,
                        "Could not count chunks for post-boot vector backfill check"
                    );
                    return;
                }
            };
            let total_usize = usize::try_from(total).unwrap_or(0);

            if loaded_count < total_usize {
                if let Some(open_model) = backfill_model {
                    tracing::info!(
                        present = loaded_count,
                        total = total_usize,
                        "Starting post-boot embedding backfill for missing chunks"
                    );
                    match open_model().await {
                        Ok(model) => {
                            if bg_cancel.is_cancelled() {
                                return;
                            }
                            match sourcework_store::embedding::prepare::prepare(&bg_db, model.as_ref())
                                .await
                            {
                                Ok(_) => {
                                    if bg_cancel.is_cancelled() {
                                        return;
                                    }
                                    match bg_runtime
                                        .refresh_loaded_generation(&startup_identity, dimension)
                                        .await
                                    {
                                        Ok(Some(updated)) => final_count = updated,
                                        Ok(None) => return,
                                        Err(error) => {
                                            tracing::warn!(
                                                %error,
                                                "Failed to refresh vector index after post-boot backfill"
                                            );
                                        }
                                    }
                                }
                                Err(error) => {
                                    tracing::warn!(
                                        %error,
                                        "Post-boot embedding backfill failed; existing vector and BM25 search remain available"
                                    );
                                }
                            }
                        }
                        Err(error) => {
                            tracing::warn!(
                                %error,
                                "Could not start embedding model for post-boot backfill; startup unaffected"
                            );
                        }
                    }
                }
            }

            if let Some(marker) = bg_marker.as_deref().filter(|m| m.exists()) {
                settle_reembed_marker(marker, Some((final_count, total_usize)));
            }
        });
        if spawned.is_none() {
            runtime_index.mark_startup_failed("background task admission closed");
        }
    } else if let Some(marker) = reembed_marker.as_deref().filter(|m| m.exists()) {
        settle_reembed_marker(marker, None);
    }
    let vector_search = runtime_index.clone() as Arc<dyn VectorSearchPort>;
    let search_service = runtime_index.clone() as Arc<dyn SearchServiceTrait>;

    let text_search = Arc::new(SqliteTextSearch::new(database.clone())) as Arc<dyn TextSearchPort>;
    let sqlite_document_repo = Arc::new(DocumentRepositoryImpl::new(database.clone()));
    let document_repo = Arc::clone(&sqlite_document_repo) as Arc<dyn DocumentRepository>;
    let document_metadata_mutator = sqlite_document_repo as Arc<dyn DocumentMetadataMutationPort>;

    let bm25_search = Arc::new(BM25Search::new(database.clone())) as Arc<dyn BM25SearchTrait>;
    let search_enrichment_service = Arc::new(SearchEnrichmentService::new(database.clone()))
        as Arc<dyn SearchEnrichmentServiceTrait>;
    let reranker = Arc::new(LlamaReranker::new(
        crate::features::search::reranker_setup::reranker_gguf_path(&models_path),
        rerank_starter,
    )?);
    reranker.spawn_idle_reaper(
        crate::features::search::engine::llama_reranker::DEFAULT_RERANKER_IDLE_TTL,
        &background,
    );

    let dynamic_embedding = embedding;
    let chunk_repository = Arc::new(
        crate::infrastructure::persistence::repositories::ChunkRepository::new(database.clone()),
    ) as Arc<dyn ChunkRepositoryPort>;
    let semantic_search_use_case = Arc::new(
        SemanticSearchUseCase::new(dynamic_embedding.clone(), vector_search.clone())
            .with_chunk_repository(Arc::clone(&chunk_repository)),
    );
    let hybrid_search_use_case = Arc::new(
        HybridSearchUseCase::new(dynamic_embedding, vector_search.clone(), text_search)
            .with_deny_filtered_vector_search(runtime_index.clone())
            .with_chunk_repository(chunk_repository)
            // Chat calls the stage; direct search and the tool executor never do.
            .with_reranker(reranker.clone()),
    );

    Ok(SearchDi {
        runtime_index,
        semantic_search_use_case,
        hybrid_search_use_case,
        reranker,
        search_service,
        bm25_search,
        search_enrichment_service,
        vector_search,
        document_repo,
        document_metadata_mutator,
    })
}

/// Search's registrar surface on `Container`.
impl Container {
    /// The app's search result cache: the search commands read it, the cache
    /// commands report and clear it, and every indexer invalidates it.
    pub fn query_cache(&self) -> &Arc<crate::features::search::query_cache::QueryCache> {
        &self.engines().query_cache
    }

    // Search (from SearchDi)
    pub fn semantic_search_use_case(&self) -> Arc<SemanticSearchUseCase> {
        Arc::clone(&self.search.semantic_search_use_case)
    }

    pub fn hybrid_search_use_case(&self) -> Arc<HybridSearchUseCase> {
        Arc::clone(&self.search.hybrid_search_use_case)
    }

    /// Get vector search service (for legacy search commands, from SearchDi)
    pub fn search_service(&self) -> Arc<dyn SearchServiceTrait> {
        Arc::clone(&self.search.search_service)
    }

    /// Get search enrichment service (for legacy search commands, from SearchDi)
    pub fn search_enrichment_service(&self) -> Arc<dyn SearchEnrichmentServiceTrait> {
        Arc::clone(&self.search.search_enrichment_service)
    }

    /// Repository accessor for document queries (from SearchDi)
    pub fn document_repository(&self) -> Arc<dyn DocumentRepository> {
        Arc::clone(&self.search.document_repo)
    }

    /// Narrow metadata-only document mutator (access tracking, rename) from SearchDi.
    pub fn document_metadata_mutator(&self) -> Arc<dyn DocumentMetadataMutationPort> {
        Arc::clone(&self.search.document_metadata_mutator)
    }

    /// Library chunks and scoped hybrid search for a feature that keeps its
    /// own copy of library documents.
    pub fn library_passages(
        &self,
    ) -> Arc<dyn sourcework_core::application::ports::LibraryPassagesPort> {
        Arc::new(crate::features::search::use_cases::LibraryPassages::new(
            self.hybrid_search_use_case(),
            self.document_repository(),
            self.chunk_repository(),
        ))
    }
}

/// Clear the post-restore marker once every chunk has a vector again, or say
/// plainly what is still missing. Clusters have no startup backfill; they
/// come back as the corpus view is recomputed.
fn settle_reembed_marker(marker: &std::path::Path, coverage: Option<(usize, usize)>) {
    match coverage {
        Some((present, total)) if present >= total => match std::fs::remove_file(marker) {
            Ok(()) => tracing::info!(
                vectors = present,
                "Restored library is fully embedded again; cleared the re-embed marker"
            ),
            Err(e) => tracing::warn!(error = %e, "Could not clear the re-embed marker"),
        },
        Some((present, total)) => tracing::warn!(
            present,
            total,
            "Restored library is still missing vectors after the backfill; keeping the \
             re-embed marker for the next launch"
        ),
        None => tracing::info!(
            "Restored library needs embeddings; they will be generated once an \
             embedding model is active"
        ),
    }
}

#[cfg(test)]
mod reembed_marker_tests {
    use super::settle_reembed_marker;

    fn marker() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir
            .path()
            .join(sourcework_core::shared::constants::REEMBED_MARKER_FILE);
        std::fs::write(&path, b"2026-09-16T00:00:00Z").unwrap();
        (dir, path)
    }

    #[test]
    fn complete_coverage_clears_the_marker() {
        let (_dir, path) = marker();
        settle_reembed_marker(&path, Some((10, 10)));
        assert!(!path.exists());
    }

    #[test]
    fn an_empty_library_counts_as_complete() {
        let (_dir, path) = marker();
        settle_reembed_marker(&path, Some((0, 0)));
        assert!(!path.exists());
    }

    #[test]
    fn missing_vectors_keep_the_marker() {
        let (_dir, path) = marker();
        settle_reembed_marker(&path, Some((3, 10)));
        assert!(path.exists());
    }

    #[test]
    fn no_active_model_keeps_the_marker() {
        let (_dir, path) = marker();
        settle_reembed_marker(&path, None);
        assert!(path.exists());
    }
}
