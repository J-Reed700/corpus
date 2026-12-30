//! Opening, saving and reloading the index file and its key map.
use super::{temp_path_for, KeyEntry, USearchVectorIndex};
use crate::vector_index::compression::VectorIndexCompression;
use sourcework_core::shared::error::{AppError, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

struct IdToKeyBorrow<'a>(&'a HashMap<Arc<str>, u64>);

impl serde::Serialize for IdToKeyBorrow<'_> {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (id, key) in self.0 {
            map.serialize_entry(id.as_ref(), key)?;
        }
        map.end()
    }
}

struct MetadataMapBorrow<'a>(&'a HashMap<u64, KeyEntry>);

impl serde::Serialize for MetadataMapBorrow<'_> {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeMap;
        #[derive(serde::Serialize)]
        struct BorrowedMeta<'b> {
            chunk_id: &'b str,
            document_id: &'b str,
        }
        let count = self
            .0
            .values()
            .filter(|entry| entry.meta.is_some() && entry.document_id.is_some())
            .count();
        let mut map = serializer.serialize_map(Some(count))?;
        for entry in self.0.values() {
            if let (Some(chunk_id), Some(doc_id)) =
                (entry.meta_chunk_id(), entry.document_id.as_deref())
            {
                map.serialize_entry(
                    entry.id.as_ref(),
                    &BorrowedMeta {
                        chunk_id,
                        document_id: doc_id,
                    },
                )?;
            }
        }
        map.end()
    }
}

/// Borrowed view of the key map for zero-clone streaming serialization.
#[derive(serde::Serialize)]
struct KeyMapBorrow<'a> {
    id_to_key: IdToKeyBorrow<'a>,
    next_key: u64,
    metadata: MetadataMapBorrow<'a>,
}

/// Serializable key map for persistence beside the USearch index file. Kept
/// as JSON: an entry is a handful of short strings, and a readable format is
/// worth more than a binary one's milliseconds.
#[derive(serde::Deserialize)]
struct KeyMapData {
    id_to_key: HashMap<String, u64>,
    next_key: u64,
    metadata: HashMap<String, SerializableMeta>,
}

/// The persisted half of [`VectorMeta`]. Chunk text is deliberately absent:
/// SQLite already holds it.
#[derive(serde::Deserialize)]
struct SerializableMeta {
    chunk_id: String,
    document_id: String,
}

impl USearchVectorIndex {
    /// Load an existing uncompressed index from disk, or create a new one.
    pub fn open_or_create(dimension: usize, index_path: PathBuf) -> Result<Self> {
        Self::open_or_create_with_compression(dimension, index_path, VectorIndexCompression::None)
    }

    /// Load an existing index from disk, or create a new one if it doesn't exist.
    ///
    /// The caller is responsible for having run
    /// [`ensure_index_layout_match`](super::super::dimension_metadata::ensure_index_layout_match)
    /// first: an index file written under a different configuration will fail
    /// to load here rather than being silently reinterpreted.
    pub fn open_or_create_with_compression(
        dimension: usize,
        index_path: PathBuf,
        compression: VectorIndexCompression,
    ) -> Result<Self> {
        let instance = Self::with_compression(dimension, Some(index_path.clone()), compression)?;
        instance.discard_stale_temporaries();

        if index_path.exists() {
            let path_str = index_path.to_string_lossy().to_string();
            // `load`, not `view`: `view` maps the file read-only for an
            // instant, allocation-free open, but this index is mutated in
            // place every time a document is indexed, and USearch cannot grow
            // or rewrite a viewed index. The startup cost `view` would save is
            // reading one already-built graph, which is exactly the cost the
            // manifest check exists to make rare.
            instance.index.load(&path_str).map_err(|e| {
                AppError::InternalError(format!("Failed to load USearch index from disk: {}", e))
            })?;

            if let Some(ref keymap_path) = instance.keymap_path {
                if keymap_path.exists() {
                    instance.load_keymap(keymap_path)?;
                } else {
                    tracing::warn!(
                        "USearch index exists but key map is missing — index will be empty until rebuild"
                    );
                }
            }

            tracing::info!(
                path = %index_path.display(),
                size = instance.index.size(),
                "USearch index loaded from disk"
            );
        } else {
            // Capacity is not reserved up front: `ensure_capacity` grows the
            // index on demand from the first insert.
            tracing::info!(
                path = %index_path.display(),
                "Created new USearch index"
            );
        }

        Ok(instance)
    }

    /// Save the index and key map to disk.
    ///
    /// Both go out through a temporary file and a rename, so a crash mid-save
    /// leaves the previous snapshot intact rather than a half-written graph
    /// USearch would refuse to load. The manifest that vouches for this
    /// snapshot is written by the caller afterwards — see
    /// the search feature's vector index manifest — because only it knows what SQLite looked like.
    pub fn save_to_disk(&self) -> Result<()> {
        self.save_snapshot().map(|_| ())
    }

    /// Return the count under the snapshot lock, before any later mutation.
    pub fn save_snapshot(&self) -> Result<usize> {
        let _snapshot = self.persistence.lock();

        let staged_index = if let Some(ref path) = self.index_path {
            // The graph and keymap are separate files. Invalidate the old
            // manifest before replacing either, so an interrupted save cannot
            // leave it certifying a mixture of snapshots with equal counts.
            let manifest = super::super::index_config::manifest_path_for(path);
            match std::fs::remove_file(&manifest) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    return Err(AppError::FileStorage(format!(
                        "Failed to invalidate vector index manifest: {e}"
                    )));
                }
            }
            super::ensure_parent_dir(path)?;
            Some((path, temp_path_for(path)))
        } else {
            None
        };

        // Writers wait while the graph is written, because USearch writes it
        // from the live index, and while the key map is captured to match it.
        // They do not wait for `fsync`, the rename or the directory syncs, and
        // searches do not wait at all (`state_for_search`).
        let (keymap_bytes, saved_count, dirty_before_commit, snapshot_at) = {
            let state = self.state.read();
            if let Some((_, ref temp)) = staged_index {
                let temp_str = temp.to_string_lossy().to_string();
                self.index.save(&temp_str).map_err(|e| {
                    let _ = std::fs::remove_file(temp);
                    AppError::FileStorage(format!("Failed to save USearch index: {}", e))
                })?;
            }
            let keymap_bytes = if self.keymap_path.is_some() {
                let data = KeyMapBorrow {
                    id_to_key: IdToKeyBorrow(&state.id_to_key),
                    next_key: self.next_key.load(Ordering::SeqCst),
                    metadata: MetadataMapBorrow(&state.entries),
                };
                Some(serde_json::to_vec(&data).map_err(|e| {
                    if let Some((_, ref temp)) = staged_index {
                        let _ = std::fs::remove_file(temp);
                    }
                    AppError::Serialization(format!("Failed to serialize key map: {e}"))
                })?)
            } else {
                None
            };
            let saved_count = self.index.size();
            let dirty_before_commit = self.dirty.lock().last_mutation;
            (
                keymap_bytes,
                saved_count,
                dirty_before_commit,
                Instant::now(),
            )
        };

        if let Some((path, temp)) = staged_index {
            // Sync the temporary graph file before atomic rename so a sudden
            // power loss cannot leave a zero-length or half-flushed index.
            // Open with write access because Windows `FlushFileBuffers`
            // rejects read-only handles with `ERROR_ACCESS_DENIED`.
            let file = std::fs::OpenOptions::new()
                .write(true)
                .open(&temp)
                .map_err(|e| {
                    let _ = std::fs::remove_file(&temp);
                    AppError::FileStorage(format!("Failed to open USearch index for sync: {e}"))
                })?;
            super::sync_and_commit_temp(file, &temp, path)?;

            tracing::debug!(path = %path.display(), "USearch index saved to disk");
        }

        if let (Some(path), Some(bytes)) = (&self.keymap_path, keymap_bytes) {
            super::write_file_atomically(path, &bytes)?;
            tracing::debug!(path = %path.display(), "Key map saved to disk");
        }

        self.dirty
            .lock()
            .saved_up_to(dirty_before_commit, snapshot_at);

        Ok(saved_count)
    }

    /// Remove temporaries a crashed save left behind.
    ///
    /// They are never read — the real files are only ever replaced by an
    /// atomic rename — but leaving a corpus-sized file lying around is not
    /// something a user should have to clean up by hand.
    fn discard_stale_temporaries(&self) {
        for path in [self.index_path.as_deref(), self.keymap_path.as_deref()]
            .into_iter()
            .flatten()
            .map(temp_path_for)
        {
            if path.exists() {
                match std::fs::remove_file(&path) {
                    Ok(()) => {
                        tracing::info!(path = %path.display(), "Removed a temporary file from an interrupted index save")
                    }
                    Err(e) => {
                        tracing::warn!(path = %path.display(), error = %e, "Could not remove a stale index temporary")
                    }
                }
            }
        }
    }

    /// Check membership for a bounded page of authoritative chunk IDs. The
    /// contents are deliberately not copied into the index.
    pub fn hydrate_content<I>(&self, rows: I) -> usize
    where
        I: IntoIterator<Item = String>,
    {
        let state = self.state.read();
        rows.into_iter()
            .filter(|id| state.id_to_key.contains_key(id.as_str()))
            .count()
    }

    /// Load the key map from a JSON file.
    fn load_keymap(&self, path: &Path) -> Result<()> {
        let file = std::fs::File::open(path)
            .map_err(|e| AppError::FileStorage(format!("Failed to open key map file: {}", e)))?;
        let reader = std::io::BufReader::new(file);
        let mut data: KeyMapData = serde_json::from_reader(reader).map_err(|e| {
            AppError::Deserialization(format!("Failed to deserialize key map: {}", e))
        })?;

        // Rebuild consolidated maps under a single lock with zero duplicate ID strings.
        let mut state = self.state.write();
        state.id_to_key.clear();
        state.entries.clear();
        state.document_to_keys.clear();
        state.id_to_key.reserve(data.id_to_key.len());
        state.entries.reserve(data.id_to_key.len());

        for (id, key) in data.id_to_key {
            let id_arc: Arc<str> = Arc::from(id.as_str());
            let entry = if let Some(m) = data.metadata.remove(&id) {
                let doc_id = state.intern_document_id(&m.document_id);
                state
                    .document_to_keys
                    .entry(Arc::clone(&doc_id))
                    .or_default()
                    .insert(key);
                KeyEntry::with_meta(Arc::clone(&id_arc), m.chunk_id, doc_id)
            } else {
                let doc_id = state.intern_document_id(id_arc.as_ref());
                state
                    .document_to_keys
                    .entry(Arc::clone(&doc_id))
                    .or_default()
                    .insert(key);
                KeyEntry::bare(Arc::clone(&id_arc), doc_id)
            };
            state.id_to_key.insert(id_arc, key);
            state.entries.insert(key, entry);
        }

        self.next_key.store(data.next_key, Ordering::SeqCst);

        Ok(())
    }
}

/// Extract the `<prefix><generation>` stem of a USearch index or companion
/// artifact (`<stem>.usearch`, `<stem>.usearch.manifest.json`, `<stem>.usearch.dim`,
/// `<stem>.usearch.vectors`, `<stem>.keymap.json`, and their `.tmp` variants).
fn vector_artifact_stem<'a>(file_name: &'a str, prefix: &str) -> Option<&'a str> {
    if !file_name.starts_with(prefix) {
        return None;
    }
    const SUFFIXES: &[&str] = &[
        ".usearch.manifest.json.tmp",
        ".usearch.manifest.json",
        ".usearch.dim.tmp",
        ".usearch.dim",
        ".usearch.vectors.tmp",
        ".usearch.vectors",
        ".usearch.keymap.json.tmp",
        ".usearch.keymap.json",
        ".keymap.json.tmp",
        ".keymap.json",
        ".usearch.tmp",
        ".usearch",
    ];
    for suffix in SUFFIXES {
        if let Some(stem) = file_name.strip_suffix(suffix) {
            if !stem.is_empty() {
                return Some(stem);
            }
        }
    }
    None
}

/// Delete superseded USearch artifact files (`<prefix><old>.*`) in `dir` that
/// do not match `active_stem` and have not been modified within `min_age`.
///
/// Only touches files matching known USearch extensions under `prefix`
/// (e.g. `"usearch-"` or `"summaries-"`). Never deletes the active generation.
pub fn gc_superseded_vector_indexes(
    dir: &Path,
    prefix: &str,
    active_stem: &str,
    min_age: Duration,
) -> usize {
    // repository-barrier-allow: GC operates directly on superseded on-disk USearch artifact files
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let now = SystemTime::now();
    let mut removed = 0usize;
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(stem) = vector_artifact_stem(name, prefix) else {
            continue;
        };
        if stem == active_stem {
            continue;
        }
        if !min_age.is_zero() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let Ok(modified) = meta.modified() else {
                continue;
            };
            let age = now.duration_since(modified).unwrap_or_default();
            if age < min_age {
                continue;
            }
        }
        match std::fs::remove_file(&path) {
            Ok(()) => {
                removed += 1;
                tracing::info!(
                    path = %path.display(),
                    active = active_stem,
                    "Removed superseded vector index artifact"
                );
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                tracing::warn!(
                    path = %path.display(),
                    error = %e,
                    "Failed to remove superseded vector index artifact"
                );
            }
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::super::{DirtyState, USearchVectorIndex};
    use std::time::{Duration, Instant};

    /// An age kept from before the save would stay past the checkpoint
    /// interval, and a long indexing run would be saved again on every tick.
    #[test]
    fn a_write_during_a_save_is_owed_from_the_snapshot_not_the_first_write() {
        let start = Instant::now();
        let seen = start + Duration::from_secs(1);
        let snapshot = start + Duration::from_secs(2);
        let during = start + Duration::from_secs(3);
        let mut dirty = DirtyState {
            dirty_since: Some(start),
            last_mutation: Some(during),
        };

        dirty.saved_up_to(Some(seen), snapshot);
        assert_eq!(dirty.dirty_since, Some(snapshot));
        assert_eq!(dirty.last_mutation, Some(during));

        dirty.saved_up_to(Some(during), during);
        assert_eq!(dirty.dirty_since, None);
        assert_eq!(dirty.last_mutation, None);
    }

    #[test]
    fn dropping_incomplete_rebuild_does_not_overwrite_existing_disk_snapshot() {
        use sourcework_core::application::ports::VectorSearchPort;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rebuild_drop.usearch");

        {
            let index = USearchVectorIndex::open_or_create(4, path.clone()).unwrap();
            index
                .add_embedding_with_content(
                    "emb_1".into(),
                    vec![1.0, 0.0, 0.0, 0.0],
                    String::new(),
                    "chunk_1".into(),
                    "doc_1".into(),
                )
                .unwrap();
            index
                .add_embedding_with_content(
                    "emb_2".into(),
                    vec![0.0, 1.0, 0.0, 0.0],
                    String::new(),
                    "chunk_2".into(),
                    "doc_2".into(),
                )
                .unwrap();
            index.save_to_disk().unwrap();
        }

        // Simulate a streaming rebuild that fails/cancels after `begin_rebuild`
        // before `finish_rebuild`. `Drop` must leave the valid snapshot intact.
        {
            let index = USearchVectorIndex::open_or_create(4, path.clone())
                .unwrap()
                .with_coalesced_saves();
            index.begin_rebuild().unwrap();
            assert!(!index.is_dirty());
        }

        let reloaded = USearchVectorIndex::open_or_create(4, path).unwrap();
        assert_eq!(
            reloaded.count(),
            2,
            "incomplete rebuild drop must not overwrite valid on-disk index"
        );
    }
}
