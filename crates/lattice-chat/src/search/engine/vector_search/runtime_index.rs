//! A shared index handle that binds or hot-rebinds embedding models at
//! runtime without restarting Lattice.
use super::IndexPersistence;
use lattice_core::application::contracts::search::engine::SearchResult;
use lattice_core::application::contracts::search::SearchResultRecord;
use lattice_core::application::ports::vector_search_port::VectorIndexEntry;
use lattice_core::application::ports::{
    EmbeddingIndexBinding, EmbeddingPort, SearchServiceTrait, VectorSearchPort,
};
use lattice_core::shared::error::{AppError, Result};
use lattice_core::shared::persistence::Database;
use lattice_core::shared::runtime::background::BackgroundTasks;
use lattice_index::vector_index::{USearchVectorIndex, VectorIndexCompression};
use lattice_store::embedding::{generation, prepare};
use parking_lot::RwLock;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
};

pub use lattice_index::vector_index::gc_superseded_vector_indexes;

/// The name every file of one vector space shares: the embedding identity,
/// plus the compression layout when there is one, because a compression switch
/// reshapes stored vectors as completely as a model change does. `None`
/// contributes no suffix, so an uncompressed vault keeps its filenames.
pub fn generation_name(identity: Option<&str>, compression: &VectorIndexCompression) -> String {
    let generation = match identity {
        Some(id) => id.replace(':', "-"),
        None => "unconfigured".to_string(),
    };
    match compression.layout_token() {
        Some(layout) => format!("{generation}-{layout}"),
        None => generation,
    }
}

struct IndexSlot {
    identity: Option<String>,
    path: PathBuf,
    index: Arc<USearchVectorIndex>,
    persistence: Option<Arc<IndexPersistence>>,
    persistence_task: Option<tokio::task::JoinHandle<()>>,
    /// True once the on-disk/rebuilt index for `identity` has been installed.
    ready: bool,
}

impl Drop for IndexSlot {
    fn drop(&mut self) {
        if let Some(persistence) = &self.persistence {
            persistence.stop();
        }
    }
}

pub struct RuntimeVectorIndex {
    /// Single active index slot. Replacing this on startup promotion or model
    /// hot-rebind drops the previous `Arc<USearchVectorIndex>` so its HNSW
    /// graph and key maps are reclaimed instead of leaking for the process
    /// lifetime.
    slot: RwLock<IndexSlot>,
    rebind_lock: tokio::sync::Mutex<()>,
    path: PathBuf,
    compression: VectorIndexCompression,
    /// The database each bind prepares and restores its generation from.
    database: Database,
    /// Where the persistence worker runs, so shutdown and rebind flush and stop it.
    background: Arc<BackgroundTasks>,
}

impl RuntimeVectorIndex {
    pub fn new(
        initial: Arc<USearchVectorIndex>,
        identity: Option<String>,
        path: PathBuf,
        compression: VectorIndexCompression,
        persistence: Option<Arc<IndexPersistence>>,
        database: Database,
        background: Arc<BackgroundTasks>,
    ) -> Self {
        let ready = identity.is_some();
        let initial_path = persistence
            .as_ref()
            .map_or_else(|| path.clone(), |p| p.index_path().to_path_buf());
        Self {
            slot: RwLock::new(IndexSlot {
                identity,
                path: initial_path,
                index: initial,
                persistence,
                persistence_task: None,
                ready,
            }),
            rebind_lock: tokio::sync::Mutex::new(()),
            path,
            compression,
            database,
            background,
        }
    }

    /// Create a deferred runtime handle backed by a lightweight empty
    /// placeholder index so application boot returns immediately with lexical
    /// (BM25) search ready while the persisted HNSW graph loads in a
    /// background task.
    ///
    /// `identity` is populated immediately so callers that inspect the active
    /// embedding identity during setup (e.g., summary tier registration) see
    /// the configured vector space without waiting on disk I/O.
    pub fn new_deferred(
        placeholder: Arc<USearchVectorIndex>,
        identity: Option<String>,
        path: PathBuf,
        compression: VectorIndexCompression,
        database: Database,
        background: Arc<BackgroundTasks>,
    ) -> Self {
        Self {
            slot: RwLock::new(IndexSlot {
                identity,
                path: path.clone(),
                index: placeholder,
                persistence: None,
                persistence_task: None,
                ready: false,
            }),
            rebind_lock: tokio::sync::Mutex::new(()),
            path,
            compression,
            database,
            background,
        }
    }

    pub fn identity(&self) -> Option<String> {
        self.slot.read().identity.clone()
    }

    /// Whether the persisted/rebuilt vector index has been loaded and promoted
    /// into this runtime handle.
    pub fn is_ready(&self) -> bool {
        self.slot.read().ready
    }

    /// Writes the index and its manifest. `None` until a model is bound and ready.
    /// Shutdown flushes through it so coalesced saves are not lost.
    pub fn persistence(&self) -> Option<Arc<IndexPersistence>> {
        self.slot.read().persistence.clone()
    }

    pub fn current(&self) -> Arc<USearchVectorIndex> {
        Arc::clone(&self.slot.read().index)
    }

    /// Load, verify, and promote the startup vector generation off the boot
    /// critical path.
    ///
    /// Serialized with [`Self::bind_first`] via `rebind_lock` so an early
    /// model load or switch never double-loads or gets overwritten by a stale
    /// startup task. Returns `Ok(None)` if another bind already promoted the
    /// index or switched models; returns `Ok(Some(vector_count))` on promotion.
    pub async fn load_startup_generation(
        &self,
        identity: String,
        dimension: usize,
        index_path: PathBuf,
    ) -> Result<Option<usize>> {
        let _rebind = self.rebind_lock.lock().await;
        {
            let guard = self.slot.read();
            if guard.ready || guard.identity.as_deref() != Some(identity.as_str()) {
                return Ok(None);
            }
        }

        let generation = generation_name(Some(&identity), &self.compression);
        let compression = self.compression.clone();
        let open_path = index_path.clone();
        let index = tokio::task::spawn_blocking(move || {
            let _check = lattice_index::vector_index::ensure_index_layout_match(
                &open_path,
                dimension,
                &compression,
            )?;
            let index = USearchVectorIndex::open_or_create_with_compression(
                dimension,
                open_path,
                compression,
            )
            .map_err(|e| {
                AppError::InternalError(format!("Failed to initialize USearch index: {}", e))
            })?
            .with_coalesced_saves();
            Ok::<_, AppError>(Arc::new(index))
        })
        .await
        .map_err(|e| AppError::InternalError(format!("Vector index open task failed: {e}")))??;

        let pool = &self.database;
        let restore = |cursor: String| {
            let database = pool.clone();
            let identity = identity.clone();
            async move { generation::restore_page(&database, &identity, dimension, &cursor, 128).await }
        };
        super::persistence::open_or_rebuild_streaming(
            &index,
            pool,
            &index_path,
            &identity,
            &generation,
            dimension,
            restore,
        )
        .await?;

        let persistence = Arc::new(IndexPersistence::new(
            Arc::clone(&index),
            pool.clone(),
            identity.clone(),
            generation.clone(),
            dimension,
            index_path.clone(),
        ));
        let persistence_task = self
            .background
            .spawn(Arc::clone(&persistence).run(self.background.token()));

        let previous = {
            let mut guard = self.slot.write();
            std::mem::replace(
                &mut *guard,
                IndexSlot {
                    identity: Some(identity.clone()),
                    path: index_path.clone(),
                    index: Arc::clone(&index),
                    persistence: Some(persistence),
                    persistence_task,
                    ready: true,
                },
            )
        };
        let placeholder_dirty = previous.index.is_dirty();
        drop(previous);

        // If an indexing write published into the temporary placeholder while
        // disk open was in flight, re-sync against SQLite once so no committed
        // vector is dropped during the transition.
        if placeholder_dirty {
            let resync = |cursor: String| {
                let database = pool.clone();
                let identity = identity.clone();
                async move {
                    generation::restore_page(&database, &identity, dimension, &cursor, 128).await
                }
            };
            super::persistence::open_or_rebuild_streaming(
                &index,
                pool,
                &index_path,
                &identity,
                &generation,
                dimension,
                resync,
            )
            .await?;
        }

        tracing::info!(
            size = index.count(),
            path = %index_path.display(),
            compression = ?self.compression,
            stored_bytes_per_vector = self.compression.bytes_per_vector(dimension),
            "USearch vector index promoted (hybrid search ready)"
        );

        Ok(Some(index.count()))
    }

    /// Re-sync the currently loaded generation after background embedding
    /// backfill completes. Returns `Ok(None)` if the active model switched
    /// while backfill was running.
    pub async fn refresh_loaded_generation(
        &self,
        identity: &str,
        dimension: usize,
        index_path: &Path,
    ) -> Result<Option<usize>> {
        let _rebind = self.rebind_lock.lock().await;
        let index = {
            let guard = self.slot.read();
            if !guard.ready
                || guard.identity.as_deref() != Some(identity)
                || guard.index.dimension() != dimension
            {
                return Ok(None);
            }
            Arc::clone(&guard.index)
        };

        let generation = generation_name(Some(identity), &self.compression);
        let pool = &self.database;
        let identity_owned = identity.to_string();
        let restore = |cursor: String| {
            let database = pool.clone();
            let identity = identity_owned.clone();
            async move { generation::restore_page(&database, &identity, dimension, &cursor, 128).await }
        };
        super::persistence::open_or_rebuild_streaming(
            &index,
            pool,
            index_path,
            identity,
            &generation,
            dimension,
            restore,
        )
        .await?;

        Ok(Some(index.count()))
    }

    /// Called inside the embedding loader's single-flight operation, before it
    /// publishes a ready model. All search and indexing consumers share this
    /// handle; switching embedding models at runtime hot-rebinds to the new
    /// model's generation and flushes/stops the previous persistence worker.
    pub async fn bind_first(&self, model: &dyn EmbeddingPort) -> Result<()> {
        let _rebind = self.rebind_lock.lock().await;
        let identity = model.model_identity();
        let dimension = model.dimension();
        {
            let guard = self.slot.read();
            if guard.ready
                && guard.identity.as_deref() == Some(identity.as_str())
                && guard.index.dimension() == dimension
            {
                return Ok(());
            }
        }

        let pool = &self.database;
        prepare::prepare(pool, model).await?;
        // Opened exactly as startup opens a bound index — same file name, same
        // compression, coalesced saves and streaming page-by-page restore — so
        // the next launch finds this index trustworthy instead of rebuilding it.
        let generation = generation_name(Some(&identity), &self.compression);
        let path = self
            .path
            .with_file_name(format!("usearch-{generation}.usearch"));

        // When hot-rebinding to the same on-disk path (e.g. same model identity
        // with a new vector dimension), stop and drain the superseded
        // persistence worker and suppress drop-time flushes on the superseded
        // index BEFORE wiping or rebuilding `path` so old-dimension data can
        // never overwrite the rebuilt index.
        let same_path_previous = {
            let mut guard = self.slot.write();
            if guard.path == path {
                Some((
                    Arc::clone(&guard.index),
                    guard.persistence.take(),
                    guard.persistence_task.take(),
                ))
            } else {
                None
            }
        };
        if let Some((old_index, old_persistence, old_task)) = same_path_previous {
            if let Some(old_persistence) = old_persistence {
                old_persistence.stop_and_discard().await;
                drop(old_persistence);
            }
            if let Some(task) = old_task {
                let _ = task.await;
            }
            old_index.discard_pending_saves();
        }

        let compression = self.compression.clone();
        let open_path = path.clone();
        let index = tokio::task::spawn_blocking(move || {
            let _layout = lattice_index::vector_index::ensure_index_layout_match(
                &open_path,
                dimension,
                &compression,
            )?;
            let index = USearchVectorIndex::open_or_create_with_compression(
                dimension,
                open_path,
                compression,
            )?
            .with_coalesced_saves();
            Ok::<_, AppError>(Arc::new(index))
        })
        .await
        .map_err(|e| {
            AppError::InternalError(format!("Vector index initialization failed: {e}"))
        })??;

        let restore = |cursor: String| {
            let database = pool.clone();
            let identity = identity.clone();
            async move { generation::restore_page(&database, &identity, dimension, &cursor, 128).await }
        };
        super::persistence::open_or_rebuild_streaming(
            &index,
            pool,
            &path,
            &identity,
            &generation,
            dimension,
            restore,
        )
        .await?;

        let persistence = Arc::new(IndexPersistence::new(
            Arc::clone(&index),
            pool.clone(),
            identity.clone(),
            generation,
            dimension,
            path.clone(),
        ));
        let persistence_task = self
            .background
            .spawn(Arc::clone(&persistence).run(self.background.token()));

        let mut previous = {
            let mut guard = self.slot.write();
            std::mem::replace(
                &mut *guard,
                IndexSlot {
                    identity: Some(identity),
                    path: path.clone(),
                    index,
                    persistence: Some(persistence),
                    persistence_task,
                    ready: true,
                },
            )
        };

        let shared_path = previous.path == path;
        if shared_path {
            previous.index.discard_pending_saves();
        }
        if let Some(old_persistence) = previous.persistence.take() {
            if shared_path {
                old_persistence.stop_and_discard().await;
            } else {
                old_persistence.stop();
                if let Err(error) = old_persistence.flush_if_dirty().await {
                    tracing::warn!(
                        %error,
                        identity = previous.identity.as_deref().unwrap_or("<unconfigured>"),
                        "Failed to flush superseded vector index during hot-rebind"
                    );
                }
            }
            drop(old_persistence);
        }
        if let Some(task) = previous.persistence_task.take() {
            let _ = task.await;
        }
        drop(previous);
        Ok(())
    }
}

#[async_trait::async_trait]
impl EmbeddingIndexBinding for RuntimeVectorIndex {
    async fn bind_first(&self, model: &dyn EmbeddingPort) -> Result<()> {
        RuntimeVectorIndex::bind_first(self, model).await
    }
}

impl VectorSearchPort for RuntimeVectorIndex {
    fn search(&self, query: &[f32], k: usize, threshold: f32) -> Result<Vec<SearchResultRecord>> {
        VectorSearchPort::search(self.current().as_ref(), query, k, threshold)
    }
    fn search_scoped(
        &self,
        query: &[f32],
        k: usize,
        threshold: f32,
        allowed: Option<&HashSet<String>>,
    ) -> Result<Vec<SearchResultRecord>> {
        self.current().search_scoped(query, k, threshold, allowed)
    }
    fn search_excluded(
        &self,
        query: &[f32],
        k: usize,
        threshold: f32,
        excluded: &HashSet<String>,
    ) -> Result<Vec<SearchResultRecord>> {
        self.current()
            .search_excluded(query, k, threshold, excluded)
    }
    fn add_embedding(&self, id: String, embedding: Vec<f32>) -> Result<()> {
        self.current().add_embedding(id, embedding)
    }
    fn add_embedding_with_content(
        &self,
        id: String,
        embedding: Vec<f32>,
        content: String,
        chunk_id: String,
        document_id: String,
    ) -> Result<()> {
        self.current()
            .add_embedding_with_content(id, embedding, content, chunk_id, document_id)
    }
    fn publish_embeddings(&self, entries: Vec<VectorIndexEntry>) -> Result<()> {
        self.current().publish_embeddings(entries)
    }
    fn remove_embedding(&self, id: &str) -> Result<()> {
        self.current().remove_embedding(id)
    }
    fn remove_embeddings(&self, ids: &[String]) -> Result<()> {
        self.current().remove_embeddings(ids)
    }
    fn clear(&self) -> Result<()> {
        self.current().clear()
    }
    fn count(&self) -> usize {
        self.current().count()
    }
    fn dimension(&self) -> usize {
        self.current().dimension()
    }
}

#[async_trait::async_trait]
impl SearchServiceTrait for RuntimeVectorIndex {
    fn search(&self, query: &[f32], k: usize) -> Result<Vec<SearchResult>> {
        SearchServiceTrait::search(self.current().as_ref(), query, k)
    }
    async fn search_with_metadata(&self, query: &[f32], k: usize) -> Result<Vec<SearchResult>> {
        self.current().search_with_metadata(query, k).await
    }
    fn search_with_threshold(
        &self,
        query: &[f32],
        k: usize,
        threshold: f32,
    ) -> Result<Vec<SearchResult>> {
        self.current().search_with_threshold(query, k, threshold)
    }
    fn batch_search(&self, queries: &[Vec<f32>], k: usize) -> Result<Vec<Vec<SearchResult>>> {
        self.current().batch_search(queries, k)
    }
}
