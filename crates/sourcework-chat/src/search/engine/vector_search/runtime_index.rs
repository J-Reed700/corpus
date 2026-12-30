//! A shared index handle that binds or hot-rebinds embedding models at
//! runtime without restarting Sourcework.
use super::persistence::QUIET_PERIOD;
use super::repository::read_source_stamp;
use super::IndexPersistence;
use parking_lot::RwLock;
use sourcework_core::application::contracts::search::engine::SearchResult;
use sourcework_core::application::contracts::search::SearchResultRecord;
use sourcework_core::application::ports::vector_search_port::VectorIndexEntry;
use sourcework_core::application::ports::{
    EmbeddingIndexBinding, EmbeddingPort, SearchServiceTrait, VectorSearchPort,
};
use sourcework_core::shared::error::{AppError, Result};
use sourcework_core::shared::persistence::Database;
use sourcework_core::shared::runtime::background::BackgroundTasks;
use sourcework_index::vector_index::{USearchVectorIndex, VectorIndexCompression};
use sourcework_store::embedding::{generation, prepare};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio_util::sync::CancellationToken;

pub use sourcework_index::vector_index::gc_superseded_vector_indexes;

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

#[derive(Debug, Clone, PartialEq, Eq)]
enum StartupState {
    Pending,
    Ready,
    NoModel,
    Failed(String),
}

struct IndexSlot {
    identity: Option<String>,
    /// The file `index` saves to, or will once loaded.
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
    /// Notifies callers waiting for startup promotion (or startup failure).
    startup: tokio::sync::watch::Sender<StartupState>,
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
        let initial_startup = if ready {
            StartupState::Ready
        } else {
            StartupState::NoModel
        };
        let index_path = persistence
            .as_ref()
            .map_or_else(|| path.clone(), |p| p.index_path().to_path_buf());
        Self {
            slot: RwLock::new(IndexSlot {
                identity,
                path: index_path,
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
            startup: tokio::sync::watch::channel(initial_startup).0,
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
        let initial_startup = if identity.is_some() {
            StartupState::Pending
        } else {
            StartupState::NoModel
        };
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
            startup: tokio::sync::watch::channel(initial_startup).0,
        }
    }

    /// Record why the deferred startup task stopped without promoting an index,
    /// waking any waiter if the index is still pending.
    pub fn mark_startup_failed(&self, reason: impl Into<String>) {
        self.finish_startup_if_pending(StartupState::Failed(reason.into()));
    }

    fn finish_startup_if_pending(&self, next: StartupState) {
        self.startup.send_if_modified(|state| {
            if matches!(state, StartupState::Pending) {
                *state = next;
                true
            } else {
                false
            }
        });
    }

    /// Wait until the startup vector index is promoted and ready, or return why
    /// it will not become ready (no active model or startup load failure).
    pub async fn wait_until_ready(&self) -> Result<()> {
        let mut rx = self.startup.subscribe();
        loop {
            match &*rx.borrow_and_update() {
                StartupState::Ready => return Ok(()),
                StartupState::NoModel => {
                    return Err(AppError::ServiceNotAvailable(
                        "No active embedding model; vector index will not load".to_owned(),
                    ));
                }
                StartupState::Failed(reason) => {
                    return Err(AppError::InternalError(format!(
                        "Vector index startup failed: {reason}"
                    )));
                }
                StartupState::Pending => {}
            }
            if rx.changed().await.is_err() {
                return Err(AppError::InternalError(
                    "Vector index startup ended before becoming ready".to_owned(),
                ));
            }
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
    /// index or switched models, or at shutdown; returns
    /// `Ok(Some(vector_count))` on promotion.
    pub async fn load_startup_generation(
        &self,
        identity: String,
        dimension: usize,
        index_path: PathBuf,
    ) -> Result<Option<usize>> {
        let cancel = self.background.token();
        // A chunk written while the rows are read can be missed, the index
        // being built is not the live one, so the load starts over. Attempts
        // are not limited: giving up leaves vector search off until the next
        // launch, and each one follows a quiet spell, so a long import is
        // waited out rather than raced. Shutdown ends the wait.
        loop {
            match self
                .promote_startup_generation(&identity, dimension, &index_path)
                .await
            {
                Err(AppError::Conflict(reason)) => {
                    tracing::info!(%reason, "Loading the vector index again once writes pause");
                    match self
                        .wait_for_quiet_sources(&identity, dimension, &cancel)
                        .await
                    {
                        Ok(true) => {}
                        Ok(false) => {
                            self.mark_startup_failed("vector index startup was cancelled");
                            return Ok(None);
                        }
                        Err(error) => {
                            self.mark_startup_failed(error.to_string());
                            return Err(error);
                        }
                    }
                }
                Ok(Some(count)) => {
                    self.startup.send_replace(StartupState::Ready);
                    return Ok(Some(count));
                }
                Ok(None) => {
                    if self.is_ready() {
                        self.startup.send_replace(StartupState::Ready);
                    } else {
                        self.mark_startup_failed("vector index startup stopped before promotion");
                    }
                    return Ok(None);
                }
                Err(error) => {
                    self.mark_startup_failed(error.to_string());
                    return Err(error);
                }
            }
        }
    }

    /// Wait until no vector source has been written for [`QUIET_PERIOD`].
    /// `false` if `cancel` fired first.
    async fn wait_for_quiet_sources(
        &self,
        identity: &str,
        dimension: usize,
        cancel: &CancellationToken,
    ) -> Result<bool> {
        let mut last = read_source_stamp(&self.database, identity, dimension).await?;
        loop {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => return Ok(false),
                _ = tokio::time::sleep(QUIET_PERIOD) => {}
            }
            let now = read_source_stamp(&self.database, identity, dimension).await?;
            if now == last {
                return Ok(true);
            }
            last = now;
        }
    }

    /// One attempt of [`Self::load_startup_generation`].
    async fn promote_startup_generation(
        &self,
        identity: &str,
        dimension: usize,
        index_path: &Path,
    ) -> Result<Option<usize>> {
        let _rebind = self.rebind_lock.lock().await;
        {
            let guard = self.slot.read();
            if guard.ready || guard.identity.as_deref() != Some(identity) {
                return Ok(None);
            }
        }

        let generation = generation_name(Some(identity), &self.compression);
        let compression = self.compression.clone();
        let open_path = index_path.to_path_buf();
        let index = tokio::task::spawn_blocking(move || {
            let _check = sourcework_index::vector_index::ensure_index_layout_match(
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
            let identity = identity.to_owned();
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

        let persistence = Arc::new(IndexPersistence::new(
            Arc::clone(&index),
            pool.clone(),
            identity.to_owned(),
            generation,
            dimension,
            index_path.to_path_buf(),
        ));
        let persistence_task = self
            .background
            .spawn(Arc::clone(&persistence).run(self.background.token()));

        let previous = {
            let mut guard = self.slot.write();
            std::mem::replace(
                &mut *guard,
                IndexSlot {
                    identity: Some(identity.to_owned()),
                    path: index_path.to_path_buf(),
                    index: Arc::clone(&index),
                    persistence: Some(persistence),
                    persistence_task,
                    ready: true,
                },
            )
        };
        let placeholder_dirty = previous.index.is_dirty();
        drop(previous);

        // A write published into the placeholder after the rows were checked
        // is not in the new index yet.
        if placeholder_dirty {
            self.publish_generation(&index, identity, dimension).await?;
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

    /// Add what a background embedding backfill prepared to the loaded index.
    /// It is not rebuilt: searches keep reading it and writes made meanwhile
    /// land in it. Returns `Ok(None)` if the active model switched while
    /// backfill was running.
    pub async fn refresh_loaded_generation(
        &self,
        identity: &str,
        dimension: usize,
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
        self.publish_generation(&index, identity, dimension).await?;
        Ok(Some(index.count()))
    }

    /// Add every stored vector of `identity` that `index` lacks, a page at a
    /// time, leaving it searchable and writable throughout.
    async fn publish_generation(
        &self,
        index: &Arc<USearchVectorIndex>,
        identity: &str,
        dimension: usize,
    ) -> Result<()> {
        let mut cursor = String::new();
        loop {
            let page =
                generation::restore_page(&self.database, identity, dimension, &cursor, 128).await?;
            if page.cursor.is_empty() {
                return Ok(());
            }
            cursor = page.cursor;
            let entries: Vec<VectorIndexEntry> = page
                .entries
                .into_iter()
                .map(
                    |(id, embedding, content, chunk_id, document_id)| VectorIndexEntry {
                        id,
                        embedding,
                        content,
                        chunk_id,
                        document_id,
                    },
                )
                .collect();
            let target = Arc::clone(index);
            tokio::task::spawn_blocking(move || target.publish_embeddings(entries))
                .await
                .map_err(|e| {
                    AppError::InternalError(format!("Vector index publish task failed: {e}"))
                })??;
        }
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
        // never overwrite the rebuilt index. The startup placeholder has no
        // file, and must go on recording writes for the load that replaces it.
        let same_path_previous = {
            let mut guard = self.slot.write();
            if guard.ready && guard.path == path {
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
            let _layout = sourcework_index::vector_index::ensure_index_layout_match(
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
        self.startup.send_replace(StartupState::Ready);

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

#[cfg(test)]
mod startup_wait_tests {
    use super::*;

    async fn deferred(identity: Option<String>) -> RuntimeVectorIndex {
        let pool = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
        let db = Database::new(pool);
        let placeholder = Arc::new(
            USearchVectorIndex::with_compression(4, None, VectorIndexCompression::None).unwrap(),
        );
        RuntimeVectorIndex::new_deferred(
            placeholder,
            identity,
            PathBuf::from("test.usearch"),
            VectorIndexCompression::None,
            db,
            Arc::new(BackgroundTasks::default()),
        )
    }

    #[tokio::test]
    async fn wait_until_ready_returns_error_when_no_model_is_active() {
        let index = deferred(None).await;
        let error = index.wait_until_ready().await.unwrap_err();
        assert!(matches!(error, AppError::ServiceNotAvailable(_)));
    }

    #[tokio::test]
    async fn wait_until_ready_returns_error_when_startup_fails() {
        let index = Arc::new(deferred(Some("model:abc".to_owned())).await);
        let waiter = Arc::clone(&index);
        let task = tokio::spawn(async move { waiter.wait_until_ready().await });
        tokio::task::yield_now().await;
        index.mark_startup_failed("corrupt index");
        let error = task.await.unwrap().unwrap_err();
        assert!(
            matches!(error, AppError::InternalError(ref msg) if msg.contains("corrupt index")),
            "unexpected error: {error:?}"
        );
    }

    #[tokio::test]
    async fn mark_startup_failed_does_not_overwrite_ready_state() {
        let pool = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
        let db = Database::new(pool);
        let initial = Arc::new(
            USearchVectorIndex::with_compression(4, None, VectorIndexCompression::None).unwrap(),
        );
        let index = RuntimeVectorIndex::new(
            initial,
            Some("model:abc".to_owned()),
            PathBuf::from("test.usearch"),
            VectorIndexCompression::None,
            None,
            db,
            Arc::new(BackgroundTasks::default()),
        );
        index.mark_startup_failed("late error");
        assert!(index.wait_until_ready().await.is_ok());
    }
}
