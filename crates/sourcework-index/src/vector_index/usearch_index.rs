//! USearch-based vector index implementation.
//!
//! # Architecture
//!
//! - USearch owns the in-RAM HNSW graph + integer keys (`u64`), persisted via
//!   atomic temp-file + `fsync` + rename
//! - Full-precision vectors for compressed indexes live in a lock-free `pread`
//!   [`RescoreVectorStore`] sidecar
//! - SQLite owns document/chunk metadata
//! - A bidirectional key map translates between string IDs and `u64` keys
//!
//! # Thread Safety
//!
//! USearch's `Index` is `Send + Sync`. All mutable state (key maps, metadata)
//! is protected by a single `RwLock<KeyState>` to prevent desynchronization
//! and TOCTOU races.

use super::compression::{VectorIndexCompression, VectorQuantization};
use super::index_config::IndexConfig;
use super::rescore_store::RescoreVectorStore;
use parking_lot::{Mutex, RwLock, RwLockReadGuard};
use sourcework_core::shared::error::AppError;
use sourcework_core::shared::error::Result;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
#[cfg(test)]
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;
use usearch::{Index, IndexOptions, MetricKind, ScalarKind};

mod mutation;
mod persistence;
mod ports;
mod search;

pub use persistence::gc_superseded_vector_indexes;

/// Capacity reserved the first time a vector is inserted into an empty index.
///
/// Deliberately modest: `ensure_capacity` doubles from here, so a large corpus
/// reaches its working size in a handful of reservations, while a small vault
/// (or a unit test) doesn't pay for 10k slots it will never use.
const INITIAL_INDEX_CAPACITY: usize = 1_024;

/// HNSW graph parameters, recorded in the manifest so retuning rebuilds
/// rather than reusing a differently shaped graph. Wide on purpose: a
/// templated corpus packs into tight clusters a narrow walk never leaves.
const HNSW_CONNECTIVITY: usize = 32;
const HNSW_EXPANSION_ADD: usize = 256;
const HNSW_EXPANSION_SEARCH: usize = 256;

/// Up to this many vectors a query is answered by an exact scan instead of the
/// graph. This removes graph traversal misses in the stored vector space;
/// compressed candidate selection can still differ from full-vector cosine.
/// The graph is still built and saved, so crossing the line needs no rebuild.
const EXACT_SEARCH_MAX_VECTORS: usize = 20_000;
/// Widest HNSW candidate window attempted during scoped graph widening before
/// falling back to an exact SIMD scan over only the in-scope vectors.
const MAX_HNSW_SCOPED_CANDIDATES: usize = 32_768;

/// When to write the index to disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SavePolicy {
    /// Write the whole index after every mutation. Correct, and fine for an
    /// index nobody bulk-loads, but indexing a thousand-document folder this
    /// way is a thousand full-corpus writes.
    Immediate,
    /// Mark the index dirty and let a flusher choose the moment — when a bulk
    /// run goes quiet, at a periodic checkpoint, and on shutdown. Safe because
    /// a launch that finds SQLite ahead of the index rebuilds from SQLite.
    Coalesced,
}

/// Compact chunk-id storage inside [`KeyEntry`] so the common `emb_<chunk_id>`
/// convention allocates zero extra strings per chunk.
#[derive(Clone, Debug)]
enum KeyMeta {
    /// Standard convention: `id == format!("emb_{chunk_id}")`.
    EmbPrefixed,
    /// `chunk_id == id`.
    SameAsId,
    /// Distinct `chunk_id` that does not match `id` or `emb_<chunk_id>`.
    Custom(Box<str>),
}

/// Consolidated per-vector metadata keyed by USearch `u64` key.
///
/// Replaces separate `key_to_id`, `key_to_document`, and `metadata` maps,
/// sharing a single interned `Arc<str>` for the vector ID with `id_to_key`
/// and a single interned `Arc<str>` per document across all of its chunks.
#[derive(Clone, Debug)]
struct KeyEntry {
    id: Arc<str>,
    document_id: Option<Arc<str>>,
    meta: Option<KeyMeta>,
}

impl KeyEntry {
    fn with_meta(id: Arc<str>, chunk_id: String, document_id: Arc<str>) -> Self {
        let meta = if id.strip_prefix("emb_") == Some(chunk_id.as_str()) {
            KeyMeta::EmbPrefixed
        } else if id.as_ref() == chunk_id.as_str() {
            KeyMeta::SameAsId
        } else {
            KeyMeta::Custom(chunk_id.into_boxed_str())
        };
        Self {
            id,
            document_id: Some(document_id),
            meta: Some(meta),
        }
    }

    fn bare(id: Arc<str>, document_id: Arc<str>) -> Self {
        Self {
            id,
            document_id: Some(document_id),
            meta: None,
        }
    }

    fn meta_chunk_id(&self) -> Option<&str> {
        match self.meta.as_ref()? {
            KeyMeta::EmbPrefixed => self.id.strip_prefix("emb_"),
            KeyMeta::SameAsId => Some(self.id.as_ref()),
            KeyMeta::Custom(custom) => Some(custom.as_ref()),
        }
    }
}

/// Whether the in-memory index has changes the file on disk does not.
#[derive(Default)]
struct DirtyState {
    /// When the index first moved ahead of the file, so a long bulk run can
    /// still be checkpointed instead of never going quiet.
    dirty_since: Option<Instant>,
    /// When it last moved, so a run that has finished can be recognised.
    last_mutation: Option<Instant>,
}

impl DirtyState {
    fn mark(&mut self) {
        let now = Instant::now();
        self.dirty_since.get_or_insert(now);
        self.last_mutation = Some(now);
    }

    /// Record a save of the index as it stood at `at`, when the newest write
    /// seen was `last_mutation`. A write that landed during the save leaves a
    /// save owed from `at`, because everything older is on disk.
    fn saved_up_to(&mut self, last_mutation: Option<Instant>, at: Instant) {
        if self.last_mutation == last_mutation {
            *self = Self::default();
        } else {
            self.dirty_since = Some(at);
        }
    }
}

/// How long the index has owed a save, and how long it has been quiet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirtyFor {
    pub since_first_mutation: std::time::Duration,
    pub since_last_mutation: std::time::Duration,
}

/// Consolidated mutable state protected by a single `RwLock`.
///
/// Keeping both key maps and metadata under one lock prevents:
/// - Desynchronization between `id_to_key` and `entries`
/// - TOCTOU races in `add_internal` (duplicate check → insert is atomic)
struct KeyState {
    /// Forward map: interned string ID → u64 key (shares `Arc<str>` with `entries`).
    id_to_key: HashMap<Arc<str>, u64>,
    /// Unified reverse + scope + chunk metadata map: u64 key → [`KeyEntry`].
    entries: HashMap<u64, KeyEntry>,
    /// Reverse scope index so a narrow document filter can visit just its keys.
    document_to_keys: HashMap<Arc<str>, HashSet<u64>>,
}

impl KeyState {
    fn intern_document_id(&self, doc_id: &str) -> Arc<str> {
        self.document_to_keys
            .get_key_value(doc_id)
            .map(|(existing, _)| Arc::clone(existing))
            .unwrap_or_else(|| Arc::from(doc_id))
    }
}

/// USearch-backed vector index implementing both `VectorSearchPort` (application layer)
/// and `SearchServiceTrait` (infrastructure layer), unifying the two parallel pipelines.
pub struct USearchVectorIndex {
    /// The USearch HNSW index (thread-safe, persistent)
    index: Index,

    /// All mutable key/metadata state under a single lock (prevents desync and TOCTOU)
    state: RwLock<KeyState>,

    /// Next available key (monotonically increasing)
    next_key: AtomicU64,

    /// Expected embedding dimension, as produced by the embedding model.
    ///
    /// This is what callers hand in and what `dimension()` reports; the
    /// dimension USearch is configured with may be smaller when truncation is
    /// active.
    dimension: usize,

    /// How vectors are stored in USearch. `None` on every existing index.
    compression: VectorIndexCompression,

    /// Full-precision vectors used to rescore over-fetched candidates.
    /// `Some` exactly when `compression.is_active()`.
    rescore: Option<RescoreVectorStore>,

    /// Largest index a query scans exactly rather than walking the graph.
    /// Always [`EXACT_SEARCH_MAX_VECTORS`] outside tests, which lower it to
    /// reach the graph path without building twenty thousand vectors.
    exact_search_max: usize,

    /// Widest HNSW candidate window attempted during scoped graph widening
    /// before falling back to an exact scan over in-scope vectors. Always
    /// [`MAX_HNSW_SCOPED_CANDIDATES`] outside tests.
    max_hnsw_scoped_candidates: usize,

    #[cfg(test)]
    exact_scope_scored: AtomicUsize,

    /// Path for persisting the index to disk
    index_path: Option<PathBuf>,

    /// Path for persisting the key map to disk
    keymap_path: Option<PathBuf>,
    /// Serialize disk snapshots (including their shared temporary filename).
    persistence: Mutex<()>,
    /// When mutations reach the disk.
    save_policy: SavePolicy,
    /// Tracks whether a save is owed, and how long the index has been quiet.
    dirty: Mutex<DirtyState>,
    /// Wakes coalesced persistence workers when a mutation marks the index dirty
    /// so idle indexes incur zero polling wakeups.
    dirty_notify: Arc<tokio::sync::Notify>,
    /// Set between `begin_rebuild` and `finish_rebuild` so a failed or cancelled
    /// rebuild never flushes an empty or partial graph over a valid on-disk file.
    rebuilding: AtomicBool,
    /// Set when another index has superseded this path on disk, preventing `Drop`
    /// or late mutations from overwriting the replacement snapshot.
    discarded: AtomicBool,
}

/// Where a file is staged before it replaces its final name.
///
/// Deterministic rather than randomized, so a crash leaves at most one stale
/// temporary per file and the next open can clear it by name.
fn temp_path_for(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".tmp");
    PathBuf::from(p)
}

/// Ensure `path`'s parent directory exists before staging a temporary file.
fn ensure_parent_dir(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            AppError::FileStorage(format!(
                "Failed to create directory for {}: {e}",
                path.display()
            ))
        })?;
    }
    Ok(())
}

/// Fsync `file` (which must be open on `temp`), drop its handle, atomically
/// rename `temp` over `target`, and sync `target`'s parent directory. Cleans up
/// `temp` if any step fails.
fn sync_and_commit_temp(file: std::fs::File, temp: &Path, target: &Path) -> Result<()> {
    if let Err(e) = file.sync_all() {
        drop(file);
        let _ = std::fs::remove_file(temp);
        return Err(AppError::FileStorage(format!(
            "Failed to sync {}: {e}",
            temp.display()
        )));
    }
    drop(file);
    std::fs::rename(temp, target).map_err(|e| {
        let _ = std::fs::remove_file(temp);
        AppError::FileStorage(format!("Failed to replace {}: {e}", target.display()))
    })?;
    sync_parent_dir(target)
}

/// Write `bytes` so that readers see either the previous file or the whole new
/// one, never a prefix of it.
pub fn write_file_atomically(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;

    ensure_parent_dir(path)?;
    let temp = temp_path_for(path);
    let mut file = std::fs::File::create(&temp)
        .map_err(|e| AppError::FileStorage(format!("Failed to write {}: {e}", temp.display())))?;
    if let Err(e) = file.write_all(bytes) {
        drop(file);
        let _ = std::fs::remove_file(&temp);
        return Err(AppError::FileStorage(format!(
            "Failed to write {}: {e}",
            temp.display()
        )));
    }
    sync_and_commit_temp(file, &temp, path)
}

/// Sync the directory containing `path` after an atomic rename so the updated
/// directory entry survives a sudden power loss on POSIX filesystems.
pub(super) fn sync_parent_dir(path: &Path) -> Result<()> {
    #[cfg(unix)]
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        let dir = std::fs::File::open(parent).map_err(|e| {
            AppError::FileStorage(format!(
                "Failed to open directory {} for sync: {e}",
                parent.display()
            ))
        })?;
        dir.sync_all().map_err(|e| {
            AppError::FileStorage(format!(
                "Failed to sync directory {}: {e}",
                parent.display()
            ))
        })?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// USearch scalar kind for a compression configuration.
fn scalar_kind_for(compression: &VectorIndexCompression) -> ScalarKind {
    match compression.quantization() {
        VectorQuantization::F32 => ScalarKind::F32,
        VectorQuantization::I8 => ScalarKind::I8,
    }
}

impl USearchVectorIndex {
    /// The state as a search reads it. A save reads it too, for as long as the
    /// graph takes to write, and a plain `read` queues behind any writer that is
    /// waiting for that save, so every search would wait for it as well. A
    /// search goes past the waiting writer, which gets its turn after the save.
    fn state_for_search(&self) -> RwLockReadGuard<'_, KeyState> {
        self.state.read_recursive()
    }

    /// Create a new uncompressed USearch vector index.
    pub fn new(dimension: usize, index_path: Option<PathBuf>) -> Result<Self> {
        Self::with_compression(dimension, index_path, VectorIndexCompression::None)
    }

    /// Create a new USearch vector index with an explicit storage configuration.
    ///
    /// `VectorIndexCompression::None` reproduces [`Self::new`] exactly. Any
    /// other configuration stores lossy vectors in USearch and keeps
    /// full-precision copies in a side store for exact rescoring.
    pub fn with_compression(
        dimension: usize,
        index_path: Option<PathBuf>,
        compression: VectorIndexCompression,
    ) -> Result<Self> {
        compression.validate(dimension)?;
        let options = IndexOptions {
            dimensions: compression.stored_dimension(dimension),
            metric: MetricKind::Cos,
            quantization: scalar_kind_for(&compression),
            connectivity: HNSW_CONNECTIVITY,
            expansion_add: HNSW_EXPANSION_ADD,
            expansion_search: HNSW_EXPANSION_SEARCH,
            multi: false,
        };

        let index = Index::new(&options).map_err(|e| {
            AppError::InternalError(format!("Failed to create USearch index: {}", e))
        })?;

        let keymap_path = index_path.as_ref().map(|p| {
            let mut keymap = p.clone();
            keymap.set_file_name(format!(
                "{}.keymap.json",
                p.file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "index".to_string())
            ));
            keymap
        });

        let rescore = compression
            .is_active()
            .then(|| RescoreVectorStore::new(dimension, index_path.as_deref()));

        Ok(Self {
            index,
            state: RwLock::new(KeyState {
                id_to_key: HashMap::new(),
                entries: HashMap::new(),
                document_to_keys: HashMap::new(),
            }),
            next_key: AtomicU64::new(1),
            dimension,
            compression,
            rescore,
            exact_search_max: EXACT_SEARCH_MAX_VECTORS,
            max_hnsw_scoped_candidates: MAX_HNSW_SCOPED_CANDIDATES,
            #[cfg(test)]
            exact_scope_scored: AtomicUsize::new(0),
            index_path,
            keymap_path,
            persistence: Mutex::new(()),
            save_policy: SavePolicy::Immediate,
            dirty: Mutex::new(DirtyState::default()),
            dirty_notify: Arc::new(tokio::sync::Notify::new()),
            rebuilding: AtomicBool::new(false),
            discarded: AtomicBool::new(false),
        })
    }

    /// Stop writing the whole index after every mutation; a flusher decides
    /// when instead. See [`SavePolicy`].
    #[must_use]
    pub fn with_coalesced_saves(mut self) -> Self {
        self.save_policy = SavePolicy::Coalesced;
        self
    }

    /// The storage configuration this index was opened with.
    pub fn compression(&self) -> &VectorIndexCompression {
        &self.compression
    }

    /// The graph and vector layout, for the manifest that decides whether this
    /// index can be reused on the next launch.
    pub fn index_config(&self) -> IndexConfig {
        IndexConfig::new(
            self.dimension,
            &self.compression,
            HNSW_CONNECTIVITY,
            HNSW_EXPANSION_ADD,
            HNSW_EXPANSION_SEARCH,
        )
    }

    /// The index holds changes the file on disk does not.
    pub fn is_dirty(&self) -> bool {
        self.dirty.lock().dirty_since.is_some()
    }

    /// How overdue a save is, or `None` when nothing is owed.
    pub fn dirty_for(&self) -> Option<DirtyFor> {
        let state = self.dirty.lock();
        let since_first_mutation = state.dirty_since?.elapsed();
        Some(DirtyFor {
            since_first_mutation,
            since_last_mutation: state
                .last_mutation
                .map_or(since_first_mutation, |at| at.elapsed()),
        })
    }

    /// Notification handle signaled whenever the index becomes dirty.
    pub fn dirty_notify(&self) -> Arc<tokio::sync::Notify> {
        Arc::clone(&self.dirty_notify)
    }

    /// Prevent future saves and drop-time flushes from writing over a
    /// replacement index that now owns the same on-disk path.
    pub fn discard_pending_saves(&self) {
        self.discarded.store(true, Ordering::Release);
        *self.dirty.lock() = DirtyState::default();
    }

    /// Record that the in-memory index moved ahead of the file, and persist it
    /// now if that is this index's policy.
    fn note_mutation(&self) -> Result<()> {
        if self.discarded.load(Ordering::Acquire) || self.rebuilding.load(Ordering::Acquire) {
            return Ok(());
        }
        self.dirty.lock().mark();
        self.dirty_notify.notify_one();
        match self.save_policy {
            SavePolicy::Immediate => self.save_to_disk(),
            SavePolicy::Coalesced => Ok(()),
        }
    }
}

/// Flush the USearch index to disk on drop.
///
/// Best-effort only. Tauri exits the process from inside its event loop, so in
/// the real app nothing that `AppHandle` owns is ever dropped; the shutdown
/// flush in the search feature's `IndexPersistence` is what actually saves.
/// This still covers tests and any index that is genuinely dropped.
impl Drop for USearchVectorIndex {
    fn drop(&mut self) {
        if self.index_path.is_some()
            && !self.rebuilding.load(Ordering::Acquire)
            && !self.discarded.load(Ordering::Acquire)
            && self.is_dirty()
        {
            if let Err(e) = self.save_to_disk() {
                // Cannot propagate errors from Drop, so log at error level
                tracing::error!(error = %e, "Failed to flush USearch index to disk during drop");
            } else {
                tracing::debug!("USearch index flushed to disk during drop");
            }
        }
    }
}

#[cfg(test)]
mod tests;
