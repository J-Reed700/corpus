//! Binding the index to a model's generation while the app runs: a model
//! chosen or loaded, or a compression setting changed.

use super::*;

impl RuntimeVectorIndex {
    /// Re-resolve compression for the currently bound model when search
    /// settings change at runtime. Returns `Ok(true)` if the vector index was
    /// rebound to a different compression layout.
    pub async fn reconfigure_compression(&self, settings: &SearchSettingsDto) -> Result<bool> {
        let (identity, model_id, dimension, current_compression) = {
            let guard = self.slot.read();
            if !guard.ready {
                return Ok(false);
            }
            let Some(identity) = guard.identity.clone() else {
                return Ok(false);
            };
            (
                identity,
                guard.model_id.clone(),
                guard.index.dimension(),
                guard.compression.clone(),
            )
        };
        let next_compression =
            resolve_vector_compression(model_id.as_deref(), settings, Some(dimension));
        if next_compression == current_compression {
            return Ok(false);
        }
        self.install_generation(&identity, model_id, dimension, next_compression)
            .await
    }

    /// Called inside the embedding loader's single-flight operation (and eagerly
    /// during active-model switch) to hot-rebind the shared vector index to
    /// `model`'s generation with per-model compression resolution.
    pub async fn bind_first(&self, model: &dyn EmbeddingPort) -> Result<()> {
        let identity = model.model_identity();
        let model_id = model.model_id().map(str::to_owned);
        let dimension = model.dimension();
        let compression = self
            .resolve_compression_for(model_id.as_deref(), dimension)
            .await;

        *self.wanted.write() = Some(identity.clone());
        let bound = async {
            {
                let _prepare = self.prepare_lock.lock().await;
                if self.serves(&identity, dimension, &compression) {
                    return Ok(true);
                }
                if self.wants(&identity) {
                    prepare::prepare(&self.database, model).await?;
                }
            }
            self.install_generation(&identity, model_id, dimension, compression)
                .await
        }
        .await;
        match bound {
            Ok(true) => Ok(()),
            Ok(false) => Err(AppError::Cancelled(
                "Another embedding model was chosen while this one was being prepared".to_owned(),
            )),
            Err(error) => {
                // The index still serves what it did before this bind.
                let mut wanted = self.wanted.write();
                if wanted.as_deref() == Some(identity.as_str()) {
                    *wanted = self.identity();
                }
                Err(error)
            }
        }
    }

    /// Whether `identity` is still the model the index should serve.
    pub(super) fn wants(&self, identity: &str) -> bool {
        self.wanted.read().as_deref() == Some(identity)
    }

    /// Whether the loaded index is exactly this generation.
    fn serves(
        &self,
        identity: &str,
        dimension: usize,
        compression: &VectorIndexCompression,
    ) -> bool {
        let guard = self.slot.read();
        guard.ready
            && guard.identity.as_deref() == Some(identity)
            && guard.index.dimension() == dimension
            && guard.compression == *compression
    }

    /// Open/rebuild and atomically install `(identity, dimension, compression)`
    /// into `self.slot`, retrying on `AppError::Conflict` after a quiet spell
    /// and replaying any writes that landed in a startup placeholder. `false`
    /// if another model was chosen meanwhile, which leaves the slot alone.
    async fn install_generation(
        &self,
        identity: &str,
        model_id: Option<String>,
        dimension: usize,
        compression: VectorIndexCompression,
    ) -> Result<bool> {
        let cancel = self.background.token();
        loop {
            match self
                .try_install_generation(identity, model_id.clone(), dimension, compression.clone())
                .await
            {
                Err(AppError::Conflict(reason)) => {
                    tracing::info!(%reason, "Rebinding the vector index once writes pause");
                    if !self
                        .wait_for_quiet_sources(identity, dimension, &cancel)
                        .await?
                    {
                        return Err(AppError::Cancelled(
                            "Vector index rebind cancelled during quiet wait".to_owned(),
                        ));
                    }
                }
                settled => return settled,
            }
        }
    }

    async fn try_install_generation(
        &self,
        identity: &str,
        model_id: Option<String>,
        dimension: usize,
        compression: VectorIndexCompression,
    ) -> Result<bool> {
        let _rebind = self.rebind_lock.lock().await;
        if !self.wants(identity) {
            return Ok(false);
        }
        if self.serves(identity, dimension, &compression) {
            return Ok(true);
        }

        let pool = &self.database;
        let generation = generation_name(Some(identity), &compression);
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

        let open_compression = compression.clone();
        let open_path = path.clone();
        let index = tokio::task::spawn_blocking(move || {
            let _layout = sourcework_index::vector_index::ensure_index_layout_match(
                &open_path,
                dimension,
                &open_compression,
            )?;
            let index = USearchVectorIndex::open_or_create_with_compression(
                dimension,
                open_path,
                open_compression,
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
            let identity = identity.to_owned();
            async move { generation::restore_page(&database, &identity, dimension, &cursor, 128).await }
        };
        super::super::persistence::open_or_rebuild_streaming(
            &index,
            pool,
            &path,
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
                    identity: Some(identity.to_owned()),
                    model_id,
                    path: path.clone(),
                    compression,
                    index: Arc::clone(&index),
                    persistence: Some(persistence),
                    persistence_task,
                    ready: true,
                },
            )
        };
        self.startup.send_replace(StartupState::Ready);

        // Replay any writes published into an unpromoted startup placeholder
        // while `open_or_rebuild_streaming` was running.
        let placeholder_dirty = !previous.ready && previous.index.is_dirty();
        let shared_path = previous.path == path;
        Self::drain_previous_slot(&mut previous, shared_path).await;
        drop(previous);

        if placeholder_dirty {
            self.publish_generation(&index, identity, dimension).await?;
        }
        Ok(true)
    }
}
