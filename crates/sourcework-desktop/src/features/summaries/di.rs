//! Summaries feature dependency injection. The tier is opt-in and off by
//! default, so nothing is built until [`register`] runs with `enabled: true`.
//! Summary vectors live in `summaries-<identity>.usearch` beside the chunk
//! index, keyed by the same identity, so a model switch starts an empty index
//! and prunes the old rows. One `USearchVectorIndex` per path is shared
//! app-wide through [`SummaryTier`].

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use async_trait::async_trait;
use parking_lot::Mutex;

use crate::features::summaries::repository::{SqliteSummaryRepository, SummaryRepositoryPort};
use crate::features::summaries::runtime::SummaryRuntimePort;
use crate::features::summaries::search::SummarySearch;
use crate::features::summaries::source::SqliteSummarySource;
use crate::features::summaries::trigger::SummaryTrigger;
use crate::features::summaries::use_cases::GenerateDocumentSummariesUseCase;
use crate::infrastructure::vector_index::USearchVectorIndex;
use crate::interfaces::di::Container;
use sourcework_core::application::ports::vector_search_port::VectorSearchPort;
use sourcework_core::application::ports::{EmbeddingPort, LLMPort, SettingsRepositoryPort};
use sourcework_core::shared::error::{AppError, Result};
use sourcework_core::shared::runtime::try_blocking;

/// Summary index file for one embedding identity.
pub fn summary_index_path(data_dir: &Path, identity: &str) -> PathBuf {
    data_dir.join(format!("summaries-{}.usearch", identity.replace(':', "-")))
}

/// The summary tier's state for one app, owned by the container: the trigger
/// indexing reports to, and the summary indexes open in memory.
#[derive(Default)]
pub struct SummaryTier {
    trigger: Arc<SummaryTrigger>,
    indexes: Mutex<HashMap<PathBuf, Weak<USearchVectorIndex>>>,
}

impl SummaryTier {
    pub fn new() -> Self {
        Self::default()
    }

    /// What every indexer tells about the documents it commits and deletes.
    pub fn trigger(&self) -> &Arc<SummaryTrigger> {
        &self.trigger
    }

    /// Prune dead cache entries and return a live index for `path` if present.
    fn lookup_cached(
        cache: &mut HashMap<PathBuf, Weak<USearchVectorIndex>>,
        path: &Path,
    ) -> Option<Arc<USearchVectorIndex>> {
        cache.retain(|_, index| index.strong_count() > 0);
        cache.get(path).and_then(Weak::upgrade)
    }

    /// The one summary index for `path`, opened on first use off the async
    /// worker thread.
    async fn shared_index(
        &self,
        path: PathBuf,
        dimension: usize,
    ) -> Result<Arc<dyn VectorSearchPort>> {
        {
            let mut cache = self.indexes.lock();
            if let Some(index) = Self::lookup_cached(&mut cache, &path) {
                return Ok(index as Arc<dyn VectorSearchPort>);
            }
        }
        let open_path = path.clone();
        let opened = try_blocking("summary index open", move || {
            USearchVectorIndex::open_or_create(dimension, open_path)
                .map(USearchVectorIndex::with_coalesced_saves)
        })
        .await?;

        let mut cache = self.indexes.lock();
        if let Some(existing) = Self::lookup_cached(&mut cache, &path) {
            return Ok(existing as Arc<dyn VectorSearchPort>);
        }
        let index = Arc::new(opened);
        cache.insert(path, Arc::downgrade(&index));
        Ok(index as Arc<dyn VectorSearchPort>)
    }

    /// Persist every open, dirty summary index to disk before process exit.
    ///
    /// Summary indexes use `SavePolicy::Coalesced` so batch indexing does not
    /// rewrite the HNSW graph after every summary; shutdown calls this so those
    /// vectors are never silently lost when Tauri exits without dropping
    /// managed state.
    pub async fn flush_all(&self) -> Result<usize> {
        let dirty: Vec<Arc<USearchVectorIndex>> = {
            let mut cache = self.indexes.lock();
            cache.retain(|_, index| index.strong_count() > 0);
            cache
                .values()
                .filter_map(Weak::upgrade)
                .filter(|index| index.is_dirty())
                .collect()
        };
        if dirty.is_empty() {
            return Ok(0);
        }
        try_blocking("summary index flush", move || {
            let mut flushed = 0usize;
            for index in dirty {
                index.save_to_disk()?;
                flushed += 1;
            }
            Ok(flushed)
        })
        .await
    }
}

/// Resolves the utility model and embedder through the container in Tauri
/// state, which is where their caches and load-once semantics live.
struct StateRuntime {
    app: tauri::AppHandle,
}

#[async_trait]
impl SummaryRuntimePort for StateRuntime {
    async fn utility_llm(&self) -> Option<Arc<dyn LLMPort>> {
        let container = tauri::Manager::try_state::<Container>(&self.app)?;
        container.get_or_load_utility_llm().await.ok().flatten()
    }

    async fn embedder(&self) -> Option<Arc<dyn EmbeddingPort>> {
        let container = tauri::Manager::try_state::<Container>(&self.app)?;
        container.get_or_load_embedding().await.ok()
    }
}

/// Wire the document/section summary tier.
///
/// Call once, after the container has been placed in Tauri state. With
/// `enabled: false` (the default) it clears any previously installed hook and
/// returns; nothing is read, opened, or generated.
pub async fn register(app: tauri::AppHandle, enabled: bool) -> Result<()> {
    let Some(container) = tauri::Manager::try_state::<Container>(&app) else {
        if !enabled {
            return Ok(());
        }
        return Err(AppError::InvalidState(
            "Summary tier registered before the container reached Tauri state".into(),
        ));
    };
    let tier = container.summary_tier();
    // Flush any dirty coalesced summary indexes off the Tokio worker thread
    // before replacing or clearing the hook's `Arc<USearchVectorIndex>`, so
    // `Drop` never runs a synchronous `save_to_disk()` on the async runtime.
    if let Err(error) = tier.flush_all().await {
        tracing::warn!(
            %error,
            "Failed to flush summary indexes before reconfiguring summary tier"
        );
    }
    if !enabled {
        tier.trigger().clear_post_index_hook();
        return Ok(());
    }
    let Some(identity) = container.search.embedding_identity() else {
        tier.trigger().clear_post_index_hook();
        tracing::info!("Summary tier idle: no active embedding model to key its index by");
        return Ok(());
    };
    let repository: Arc<dyn SummaryRepositoryPort> =
        Arc::new(SqliteSummaryRepository::new(container.database().clone()));
    // Rows under a superseded identity point into a vector index that no longer
    // exists. Dropping them is the same "rebuild rather than mix vector spaces"
    // rule the chunk index follows.
    let pruned = repository.prune_other_identities(&identity).await?;
    if pruned > 0 {
        tracing::info!(pruned, "Dropped summaries from a previous embedding model");
    }
    let summary_path = summary_index_path(container.core.data_dir(), &identity);
    let index = tier
        .shared_index(
            summary_path.clone(),
            container.search.vector_search().dimension(),
        )
        .await?;
    // Reclaim superseded `summaries-*.usearch` files left behind by previous
    // embedding models once the active summary index has opened cleanly.
    if let (Some(dir), Some(active_stem)) = (
        summary_path.parent().map(Path::to_path_buf),
        summary_path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::to_owned),
    ) {
        container.core.background().spawn(async move {
            const SUPERSEDED_SUMMARY_INDEX_MAX_AGE: std::time::Duration =
                std::time::Duration::from_secs(24 * 60 * 60);
            match try_blocking("gc superseded summary indexes", move || {
                Ok(
                    crate::infrastructure::vector_index::gc_superseded_vector_indexes(
                        &dir,
                        "summaries-",
                        &active_stem,
                        SUPERSEDED_SUMMARY_INDEX_MAX_AGE,
                    ),
                )
            })
            .await
            {
                Ok(removed) if removed > 0 => {
                    tracing::info!(removed, "Removed superseded summary vector index file(s)");
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(%error, "Failed to sweep superseded summary vector indexes");
                }
            }
        });
    }
    tier.trigger().register_post_index_hook(
        Arc::new(GenerateDocumentSummariesUseCase::new(
            true,
            identity.clone(),
            Arc::new(SqliteSummarySource::new(container.database().clone())),
            repository,
            index,
            Arc::new(StateRuntime { app: app.clone() }),
        )),
        container.database().clone(),
        container.core.background(),
    );
    tracing::info!(%identity, "Summary tier enabled");
    Ok(())
}

/// Read the `search.summary_index_enabled` setting, failing closed so a
/// disabled or unreadable preference never retrieves stored summaries.
async fn is_summary_index_enabled(settings_repo: &dyn SettingsRepositoryPort) -> bool {
    match settings_repo.get_all().await {
        Ok(settings) => settings.search.summary_index_enabled,
        Err(error) => {
            tracing::warn!(%error, "Could not read search settings; skipping summary tier");
            false
        }
    }
}

/// Whether the summary tier should retrieve summaries for `identity`: requires
/// `search.summary_index_enabled` to be on and at least one stored summary row.
async fn summary_retrieval_ready(
    settings_repo: &dyn SettingsRepositoryPort,
    repository: &dyn SummaryRepositoryPort,
    identity: &str,
) -> bool {
    if !is_summary_index_enabled(settings_repo).await {
        return false;
    }
    match repository.count_for_identity(identity).await {
        Ok(0) => false,
        Ok(_) => true,
        Err(error) => {
            tracing::warn!(%error, "Could not read summary counts; skipping summary tier");
            false
        }
    }
}

/// Build [`SummarySearch`] by loading the embedder *before* opening the summary
/// vector index so the opened index always matches the loaded embedder's
/// identity and dimension (never a stale pre-load identity).
async fn build_summary_search<F, Fut>(
    settings_repo: &dyn SettingsRepositoryPort,
    repository: Arc<dyn SummaryRepositoryPort>,
    tier: &SummaryTier,
    data_dir: &Path,
    load_embedder: F,
) -> Option<Arc<SummarySearch>>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<Arc<dyn EmbeddingPort>>>,
{
    if !is_summary_index_enabled(settings_repo).await {
        return None;
    }
    let embedder = load_embedder()
        .await
        .map_err(|error| tracing::warn!(%error, "Summary tier has no embedder"))
        .ok()?;
    match embedder.is_ready().await {
        Ok(true) => {}
        Ok(false) => return None,
        Err(error) => {
            tracing::warn!(%error, "Summary tier embedder readiness check failed");
            return None;
        }
    }
    let identity = embedder.model_identity();
    if !summary_retrieval_ready(settings_repo, repository.as_ref(), &identity).await {
        return None;
    }
    let index = tier
        .shared_index(
            summary_index_path(data_dir, &identity),
            embedder.dimension(),
        )
        .await
        .map_err(|error| tracing::warn!(%error, "Could not open the summary index"))
        .ok()?;
    Some(Arc::new(SummarySearch::new(index, repository, embedder)))
}

/// Summaries' registrar surface on `Container`.
impl Container {
    /// The summary tier's trigger and open indexes: one per app, shared by
    /// the indexers that report to it and the turns that search it.
    pub fn summary_tier(&self) -> &Arc<SummaryTier> {
        &self.engines().summary_tier
    }

    /// Re-register (or disable/clear) the summary tier after an active
    /// embedding model switch/clear or a `search.summary_index_enabled` toggle.
    pub async fn refresh_summary_tier(&self) {
        let enabled = is_summary_index_enabled(self.settings_repository().as_ref()).await;
        if let Some(app) = self.runtime().app_handle.clone() {
            if let Err(error) = register(app, enabled).await {
                tracing::warn!(%error, enabled, "Failed to refresh summary tier");
            }
            return;
        }
        // Headless / test container without an AppHandle: still flush and clear
        // the hook when disabled or when no embedding model is bound.
        if !enabled || self.search.embedding_identity().is_none() {
            if let Err(error) = self.summary_tier().flush_all().await {
                tracing::warn!(%error, "Failed to flush summary indexes while clearing hook");
            }
            self.summary_tier().trigger().clear_post_index_hook();
        }
    }

    /// The summary retrieval tier, or `None` when it has nothing to offer.
    ///
    /// `None` is the default and the common case: `summary_index_enabled` is
    /// off, no active embedding model, or no summaries stored under it.
    pub async fn summary_search(&self) -> Option<Arc<SummarySearch>> {
        // Fast gate: skip loading the embedder when no embedding model is bound.
        self.search.embedding_identity()?;
        let repository: Arc<dyn SummaryRepositoryPort> =
            Arc::new(SqliteSummaryRepository::new(self.database().clone()));
        build_summary_search(
            self.settings_repository().as_ref(),
            repository,
            self.summary_tier(),
            self.core.data_dir(),
            || self.get_or_load_embedding(),
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::summaries::entity::DocumentSummary;
    use sourcework_core::application::contracts::settings::{SettingsCategory, SettingsDto};
    use sourcework_core::application::ports::summary_search::SummaryLevel;
    use sourcework_core::application::ports::MockSettingsRepository;
    use sourcework_core::shared::persistence::Database;

    #[tokio::test]
    async fn summary_retrieval_stops_immediately_when_setting_is_disabled() {
        let pool = sourcework_core::shared::testing::sqlite::migrated_in_memory()
            .await
            .unwrap();
        sqlx::query("PRAGMA foreign_keys = ON")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO documents (id, file_path, file_name, size_bytes, modified_at, checksum) \
             VALUES ('doc-1', '/library/manual.pdf', 'manual.pdf', 1, '2026-09-16', 'doc-1')",
        )
        .execute(&pool)
        .await
        .unwrap();

        let db = Database::new(pool);
        let repository = SqliteSummaryRepository::new(db);
        let identity = "test-embedder:v1";
        let row = DocumentSummary::new(
            "doc-1",
            None,
            SummaryLevel::Document,
            "Flight manual summary.",
            identity,
        );
        repository
            .replace_for_document("doc-1", identity, std::slice::from_ref(&row))
            .await
            .unwrap();
        assert_eq!(repository.count_for_identity(identity).await.unwrap(), 1);

        // Enabled with existing rows -> retrieval active.
        let mut enabled_settings = SettingsDto::default();
        enabled_settings.search.summary_index_enabled = true;
        let settings_repo = MockSettingsRepository::with_settings(enabled_settings);
        assert!(summary_retrieval_ready(&settings_repo, &repository, identity).await);
        // Enabled with no rows for a different identity -> inactive.
        assert!(!summary_retrieval_ready(&settings_repo, &repository, "other-embedder:v1").await);

        // Turning summary_index_enabled off immediately stops retrieval even while rows stay in SQLite.
        settings_repo
            .update(
                Some(SettingsCategory::Search),
                HashMap::from([("summaryIndexEnabled".into(), serde_json::json!(false))]),
            )
            .await
            .unwrap();
        assert_eq!(repository.count_for_identity(identity).await.unwrap(), 1);
        assert!(!summary_retrieval_ready(&settings_repo, &repository, identity).await);
    }

    #[tokio::test]
    async fn flush_all_persists_coalesced_summary_vectors_to_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = summary_index_path(dir.path(), "test-model:v1");
        let tier = SummaryTier::new();
        let index = tier.shared_index(path.clone(), 4).await.unwrap();
        index
            .add_embedding_with_content(
                "summary-1".to_string(),
                vec![1.0, 0.0, 0.0, 0.0],
                "summary text".to_string(),
                "summary-1".to_string(),
                "doc-1".to_string(),
            )
            .unwrap();

        let flushed = tier.flush_all().await.unwrap();
        assert_eq!(flushed, 1);

        // Re-opening from disk must see the persisted summary vector.
        let reopened = USearchVectorIndex::open_or_create(4, path).unwrap();
        assert_eq!(reopened.count(), 1);
    }

    #[tokio::test]
    async fn build_summary_search_loads_embedder_before_opening_index_for_its_identity() {
        struct StubEmbedder {
            identity: String,
            dim: usize,
        }

        #[async_trait]
        impl EmbeddingPort for StubEmbedder {
            async fn embed_single(&self, _: &str) -> Result<Vec<f32>> {
                Ok(vec![0.5; self.dim])
            }
            async fn embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
                Ok(vec![vec![0.5; self.dim]; texts.len()])
            }
            fn model_identity(&self) -> String {
                self.identity.clone()
            }
            fn dimension(&self) -> usize {
                self.dim
            }
            async fn is_ready(&self) -> Result<bool> {
                Ok(true)
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let pool = sourcework_core::shared::testing::sqlite::migrated_in_memory()
            .await
            .unwrap();
        sqlx::query("PRAGMA foreign_keys = ON")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO documents (id, file_path, file_name, size_bytes, modified_at, checksum) \
             VALUES ('doc-1', '/library/manual.pdf', 'manual.pdf', 1, '2026-09-16', 'doc-1')",
        )
        .execute(&pool)
        .await
        .unwrap();

        let db = Database::new(pool);
        let repository: Arc<dyn SummaryRepositoryPort> = Arc::new(SqliteSummaryRepository::new(db));
        let model_b_identity = "embedder-b:v2";
        let row = DocumentSummary::new(
            "doc-1",
            None,
            SummaryLevel::Document,
            "Summary for model B.",
            model_b_identity,
        );
        repository
            .replace_for_document("doc-1", model_b_identity, std::slice::from_ref(&row))
            .await
            .unwrap();

        let mut settings = SettingsDto::default();
        settings.search.summary_index_enabled = true;
        let settings_repo = MockSettingsRepository::with_settings(settings);
        let tier = SummaryTier::new();

        // When the embedder switches to model B (dim=6) during load, summary_search
        // must open `summaries-embedder-b-v2.usearch` with dim=6 (never a pre-load identity).
        let search = build_summary_search(
            &settings_repo,
            Arc::clone(&repository),
            &tier,
            dir.path(),
            || async {
                Ok(Arc::new(StubEmbedder {
                    identity: model_b_identity.to_owned(),
                    dim: 6,
                }) as Arc<dyn EmbeddingPort>)
            },
        )
        .await;
        assert!(search.is_some());
        let expected_path = summary_index_path(dir.path(), model_b_identity);
        let opened = tier
            .indexes
            .lock()
            .get(&expected_path)
            .and_then(Weak::upgrade);
        let opened = opened.expect("summary index for loaded embedder must be opened");
        assert_eq!(opened.dimension(), 6);
    }
}
