//! Embedding lifecycle: readiness, single-flight loading, and failure memory.
use std::{
    future::Future,
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

use crate::embedding::loading::EmbeddingLoader;
use async_trait::async_trait;
use sourcework_core::application::ports::{
    EmbeddingModelLoadPort, EmbeddingPort, LoadedEmbeddingModelPort,
};
use sourcework_core::shared::error::{AppError, Result};
use sourcework_core::shared::runtime::background::BackgroundTasks;

/// How long a model that failed to load is not loaded again.
const RELOAD_AFTER_FAILURE: Duration = Duration::from_secs(60);

/// Default idle window after which an unused embedding server (~0.5–1.5 GB) is
/// evicted so idle sessions do not keep it resident in RAM/VRAM. Reloads
/// transparently on the next search, chat, or indexing call.
pub const DEFAULT_EMBEDDING_IDLE_TTL: Duration = Duration::from_secs(5 * 60);

/// A port that failed to load, with the generation and time it failed at.
struct FailedLoad {
    generation: u64,
    failed_at: Instant,
    port: Arc<dyn EmbeddingPort>,
}

use crate::ml::model_cache::ModelCache;

pub struct EmbeddingRuntime {
    cache: ModelCache<(), Arc<dyn EmbeddingPort>>,
    // Serializes failure updates with invalidation, never held across awaits.
    failed: parking_lot::Mutex<Option<FailedLoad>>,
    /// Updated on every cache hit, load publication, or current-model read so
    /// the idle reaper unloads only after `idle_ttl` without activity.
    last_used: parking_lot::Mutex<Instant>,
}

impl Default for EmbeddingRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl EmbeddingRuntime {
    pub fn new() -> Self {
        Self {
            cache: ModelCache::new(),
            failed: parking_lot::Mutex::new(None),
            last_used: parking_lot::Mutex::new(Instant::now()),
        }
    }

    fn touch(&self) {
        *self.last_used.lock() = Instant::now();
    }

    /// Evict the cached embedding model if it has been unused for at least
    /// `idle_ttl` and no external caller currently holds a clone of the port.
    /// Dropping the port stops its backing `llama-server` sidecar.
    pub fn reap_if_idle(&self, idle_ttl: Duration) -> bool {
        if self.last_used.lock().elapsed() < idle_ttl {
            return false;
        }
        let evicted = self.cache.evict_if(|model| {
            // Strong count == 1 means only the cache holds the port; any
            // in-flight indexing/search caller holds a second Arc and keeps
            // the server alive until it finishes.
            if Arc::strong_count(model) > 1 {
                // Idle time counts from when it is let go, so a long call's
                // caller still finds the model right after it.
                self.touch();
                return false;
            }
            self.last_used.lock().elapsed() >= idle_ttl
        });
        if let Some(model) = evicted {
            drop(model);
            tracing::info!(
                idle_secs = idle_ttl.as_secs(),
                "embedding.model.evicted_idle"
            );
            return true;
        }
        false
    }

    /// Spawn an event-driven background reaper that evicts the embedding model
    /// after `idle_ttl` of inactivity. Parks with zero wakeups when unloaded.
    pub fn spawn_idle_reaper(self: &Arc<Self>, idle_ttl: Duration, background: &BackgroundTasks) {
        let weak: Weak<Self> = Arc::downgrade(self);
        let mut changes = self.changes();
        let cancel = background.token();
        let _ = background.spawn(async move {
            loop {
                let Some(runtime) = weak.upgrade() else {
                    break;
                };
                if !runtime.cache.is_populated() {
                    drop(runtime);
                    tokio::select! {
                        biased;
                        _ = cancel.cancelled() => break,
                        changed = changes.changed() => {
                            if changed.is_err() {
                                break;
                            }
                        }
                    }
                    continue;
                }
                // A model still held when its time is up has its time started
                // again, so the reaper does not wake over and over meanwhile.
                let wait = idle_ttl
                    .saturating_sub(runtime.last_used.lock().elapsed())
                    .max(Duration::from_secs(1));
                drop(runtime);

                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => break,
                    changed = changes.changed() => {
                        if changed.is_err() {
                            break;
                        }
                    }
                    _ = tokio::time::sleep(wait) => {
                        let Some(runtime) = weak.upgrade() else {
                            break;
                        };
                        runtime.reap_if_idle(idle_ttl);
                    }
                }
            }
        });
    }

    /// Whether the embedding model is being loaded now.
    pub fn is_loading(&self) -> bool {
        self.cache.is_loading()
    }

    /// Moves when a load of the embedding model starts and when it ends.
    pub fn changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.cache.changes()
    }

    pub fn invalidate(&self) {
        let mut failed = self.failed.lock();
        self.cache.invalidate();
        *failed = None;
    }

    fn invalidate_generation(&self, generation: u64) {
        let mut failed = self.failed.lock();
        if self.cache.generation() == generation {
            self.cache.invalidate();
            *failed = None;
        }
    }

    /// The failed port of the current generation, however long ago it failed.
    fn failed_port(&self) -> Option<Arc<dyn EmbeddingPort>> {
        let failed = self.failed.lock();
        failed
            .as_ref()
            .filter(|f| f.generation == self.cache.generation())
            .map(|f| Arc::clone(&f.port))
    }

    /// The failed port of `generation` while it is within the reload delay.
    fn recent_failure(&self, generation: u64) -> Option<Arc<dyn EmbeddingPort>> {
        let failed = self.failed.lock();
        failed
            .as_ref()
            .filter(|f| {
                f.generation == generation
                    && self.cache.generation() == generation
                    && f.failed_at.elapsed() < RELOAD_AFTER_FAILURE
            })
            .map(|f| Arc::clone(&f.port))
    }

    pub async fn get_or_load<F, Fut>(&self, load: F) -> Result<Arc<dyn EmbeddingPort>>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<Arc<dyn EmbeddingPort>>>,
    {
        let generation = self.cache.generation();
        if let Some(model) = self.cache.get(&(), generation) {
            match model.is_ready().await {
                Ok(true) => {
                    self.touch();
                    return Ok(model);
                }
                Ok(false) => self.invalidate_generation(generation),
                Err(error) => {
                    tracing::warn!(%error, "Cached embedding readiness check failed");
                    self.invalidate_generation(generation);
                }
            }
        }
        // Capture before the loader reads configuration or the active model.
        let generation = self.cache.generation();
        let loaded = self
            .cache
            .get_or_load_with_policy((), generation, || async {
                let load_generation = self.cache.generation();
                if let Some(port) = self.recent_failure(load_generation) {
                    return Ok::<_, AppError>((Some(port), false));
                }
                let model = load().await?;
                let cacheable = match model.is_ready().await {
                    Ok(ready) => ready,
                    Err(error) => {
                        tracing::warn!(%error, "Loaded embedding readiness check failed; not caching");
                        false
                    }
                };
                {
                    let mut failed = self.failed.lock();
                    if self.cache.generation() == load_generation {
                        *failed = (!cacheable && model.load_failure().is_some()).then(|| {
                            FailedLoad {
                                generation: load_generation,
                                failed_at: Instant::now(),
                                port: Arc::clone(&model),
                            }
                        });
                    }
                }
                if cacheable {
                    self.touch();
                }
                Ok((Some(model), cacheable))
            })
            .await?
            .ok_or_else(|| AppError::InternalError("Embedding loader returned no model".into()))?;
        self.touch();
        Ok(loaded)
    }

    /// Atomically stop the cached embedding server if it has zero in-flight
    /// requests and holds GPU memory, evicting the stopped handle from cache.
    pub async fn try_stop_if_idle(&self) -> Option<(String, u64)> {
        self.cache
            .try_evict_if_async(|model| async move { model.try_stop_if_idle().await })
            .await
    }
}

/// The process's embedding runtime paired with the loader it falls back to:
/// everything `Container::get_or_load_embedding` uses, as a value that can be
/// held without the container. The vault note sink holds one, because the
/// vault writer is owned by the container and must not point back at it.
#[derive(Clone)]
pub struct ActiveEmbedding {
    runtime: Arc<EmbeddingRuntime>,
    loader: EmbeddingLoader,
}

impl ActiveEmbedding {
    pub fn new(runtime: Arc<EmbeddingRuntime>, loader: EmbeddingLoader) -> Self {
        Self { runtime, loader }
    }

    /// A ready cached model, or a single-flight load through the loader,
    /// subject to the runtime's reload delay after a failed load.
    pub async fn get_or_load(&self) -> Result<Arc<dyn EmbeddingPort>> {
        self.runtime
            .get_or_load(|| async { Ok(self.loader.load().await) })
            .await
    }
}

#[async_trait]
impl EmbeddingModelLoadPort for ActiveEmbedding {
    async fn get_or_load(&self) -> Result<Arc<dyn EmbeddingPort>> {
        ActiveEmbedding::get_or_load(self).await
    }
}

impl LoadedEmbeddingModelPort for EmbeddingRuntime {
    fn current_model(&self) -> Option<Arc<dyn EmbeddingPort>> {
        let model = self
            .cache
            .get(&(), self.cache.generation())
            .or_else(|| self.failed_port())?;
        self.touch();
        Some(model)
    }
}

#[async_trait]
impl crate::llm::instances::IdleServer for EmbeddingRuntime {
    async fn try_stop_if_idle(&self) -> Option<(String, u64)> {
        EmbeddingRuntime::try_stop_if_idle(self).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TestModel(AtomicUsize);

    #[async_trait::async_trait]
    impl EmbeddingPort for TestModel {
        async fn embed_single(&self, _: &str) -> Result<Vec<f32>> {
            Ok(vec![1.0])
        }
        async fn embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
            Ok(vec![vec![1.0]; texts.len()])
        }
        fn dimension(&self) -> usize {
            1
        }
        async fn is_ready(&self) -> Result<bool> {
            match self.0.load(Ordering::SeqCst) {
                2 => Err(AppError::Other("readiness failed".into())),
                n => Ok(n == 1),
            }
        }
    }

    fn ready() -> Arc<dyn EmbeddingPort> {
        Arc::new(TestModel(AtomicUsize::new(1)))
    }

    /// Loads through the runtime the way [`ActiveEmbedding`] does, from a
    /// loader that yields `loads`, or with nothing installed.
    struct Loader {
        runtime: Arc<EmbeddingRuntime>,
        loads: Option<Arc<dyn EmbeddingPort>>,
    }

    #[async_trait::async_trait]
    impl EmbeddingModelLoadPort for Loader {
        async fn get_or_load(&self) -> Result<Arc<dyn EmbeddingPort>> {
            self.runtime
                .get_or_load(|| async {
                    Ok(self.loads.clone().unwrap_or_else(|| {
                        Arc::new(
                            sourcework_core::application::ports::UnavailableEmbedding::not_installed(),
                        )
                    }))
                })
                .await
        }
    }

    fn dynamic(
        runtime: &Arc<EmbeddingRuntime>,
        loads: Option<Arc<dyn EmbeddingPort>>,
    ) -> crate::embedding::service::DynamicEmbedding {
        crate::embedding::service::DynamicEmbedding::new(
            runtime.clone(),
            Arc::new(Loader {
                runtime: runtime.clone(),
                loads,
            }),
        )
    }

    #[tokio::test]
    async fn a_call_loads_an_unloaded_model_and_a_getter_does_not() {
        let runtime = Arc::new(EmbeddingRuntime::new());
        let port = dynamic(&runtime, Some(ready()));
        assert!(!port.is_ready().await.unwrap());
        assert_eq!(port.model_identity(), "unavailable");
        assert!(port.load_failure().is_none());
        assert!(runtime.current_model().is_none());

        assert_eq!(port.embed_query("text").await.unwrap(), vec![1.0]);
        assert!(port.is_ready().await.unwrap());

        runtime.invalidate();
        assert_eq!(port.split_text("text", "").await.unwrap().len(), 1);
        assert!(runtime.current_model().is_some());
    }

    #[tokio::test]
    async fn dynamic_consumers_follow_provider_and_preserve_degraded_errors() {
        let runtime = Arc::new(EmbeddingRuntime::new());
        let port = dynamic(&runtime, None);
        let service = dynamic(&runtime, None);
        assert!(matches!(
            port.split_text("text", "").await,
            Err(AppError::AiModelsNotInstalled(_))
        ));
        assert!(matches!(
            port.embed_single("text").await,
            Err(AppError::AiModelsNotInstalled(_))
        ));
        assert!(!port.is_ready().await.unwrap());
        runtime.get_or_load(|| async { Ok(ready()) }).await.unwrap();
        assert_eq!(port.embed_single("text").await.unwrap(), vec![1.0]);
        assert_eq!(service.embed_single("text").await.unwrap(), vec![1.0]);
        runtime.invalidate();
        assert!(matches!(
            service.embed_single("text").await,
            Err(AppError::AiModelsNotInstalled(_))
        ));
        assert!(!port.is_ready().await.unwrap());
    }

    fn failed() -> Arc<dyn EmbeddingPort> {
        Arc::new(
            sourcework_core::application::ports::UnavailableEmbedding::failed_to_load(
                AppError::ModelLoadFailed("weights are corrupt".into()),
            ),
        )
    }

    #[tokio::test]
    async fn a_dynamic_port_over_a_failed_load_reports_the_load_error() {
        let runtime = Arc::new(EmbeddingRuntime::new());
        let port = dynamic(&runtime, Some(ready()));
        runtime
            .get_or_load(|| async { Ok(failed()) })
            .await
            .unwrap();

        let error = port.embed_query("text").await.unwrap_err();

        assert!(
            matches!(&error, AppError::ModelLoadFailed(m) if m == "weights are corrupt"),
            "the load failure was lost: {error}"
        );
        assert!(port.load_failure().is_some());
    }

    #[tokio::test]
    async fn a_dynamic_port_over_a_failed_load_refuses_to_split_text_with_the_load_error() {
        let runtime = Arc::new(EmbeddingRuntime::new());
        let port = dynamic(&runtime, Some(ready()));
        runtime
            .get_or_load(|| async { Ok(failed()) })
            .await
            .unwrap();

        let error = port.split_text("text", "").await.unwrap_err();

        assert!(matches!(&error, AppError::ModelLoadFailed(m) if m == "weights are corrupt"));
    }

    #[tokio::test]
    async fn a_failed_load_is_not_retried_within_the_delay() {
        let runtime = EmbeddingRuntime::new();
        let calls = AtomicUsize::new(0);
        for _ in 0..2 {
            let port = runtime
                .get_or_load(|| async {
                    calls.fetch_add(1, Ordering::SeqCst);
                    Ok(failed())
                })
                .await
                .unwrap();
            assert!(port.load_failure().is_some());
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn concurrent_loads_share_a_ready_model() {
        let runtime = EmbeddingRuntime::new();
        let calls = AtomicUsize::new(0);
        let load = || async {
            calls.fetch_add(1, Ordering::SeqCst);
            tokio::task::yield_now().await;
            Ok(ready())
        };
        let (a, b) = tokio::join!(runtime.get_or_load(load), runtime.get_or_load(load));
        assert!(Arc::ptr_eq(&a.unwrap(), &b.unwrap()));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn degraded_and_readiness_error_models_are_returned_but_not_cached() {
        let runtime = EmbeddingRuntime::new();
        for state in [0, 2] {
            let model: Arc<dyn EmbeddingPort> = Arc::new(TestModel(AtomicUsize::new(state)));
            let returned = runtime
                .get_or_load(|| async { Ok(model.clone()) })
                .await
                .unwrap();
            assert!(Arc::ptr_eq(&model, &returned));
            assert!(runtime.current_model().is_none());
        }
        runtime.get_or_load(|| async { Ok(ready()) }).await.unwrap();
        assert!(runtime.current_model().is_some());
    }

    #[tokio::test]
    async fn unhealthy_cached_model_is_replaced() {
        for state in [0, 2] {
            let runtime = EmbeddingRuntime::new();
            let original = Arc::new(TestModel(AtomicUsize::new(1)));
            runtime
                .get_or_load(|| async { Ok(original.clone() as Arc<dyn EmbeddingPort>) })
                .await
                .unwrap();
            original.0.store(state, Ordering::SeqCst);
            let replacement = ready();
            let result = runtime
                .get_or_load(|| async { Ok(replacement.clone()) })
                .await
                .unwrap();
            assert!(Arc::ptr_eq(&result, &replacement));
        }
    }

    #[tokio::test]
    async fn a_failed_load_is_retried_after_the_delay_and_forgotten_on_invalidation() {
        let runtime = EmbeddingRuntime::new();
        runtime
            .get_or_load(|| async { Ok(failed()) })
            .await
            .unwrap();
        let again = runtime
            .get_or_load(|| async { panic!("the failure must suppress the loader") })
            .await
            .unwrap();
        assert!(again.load_failure().is_some());
        assert!(runtime.current_model().unwrap().load_failure().is_some());
        runtime.failed.lock().as_mut().unwrap().failed_at =
            Instant::now() - Duration::from_secs(61);
        runtime.get_or_load(|| async { Ok(ready()) }).await.unwrap();
        assert!(runtime.failed.lock().is_none());
        runtime.invalidate();
        runtime
            .get_or_load(|| async { Ok(failed()) })
            .await
            .unwrap();
        runtime.invalidate();
        assert!(runtime.current_model().is_none());
        runtime.get_or_load(|| async { Ok(ready()) }).await.unwrap();
    }

    #[tokio::test]
    async fn invalidated_load_cannot_publish_model_or_failure() {
        let runtime = EmbeddingRuntime::new();
        runtime
            .get_or_load(|| async {
                runtime.invalidate();
                Ok(ready())
            })
            .await
            .unwrap();
        assert!(runtime.current_model().is_none());
        runtime
            .get_or_load(|| async {
                runtime.invalidate();
                Ok(failed())
            })
            .await
            .unwrap();
        assert!(runtime.failed.lock().is_none());
        assert!(runtime.current_model().is_none());
        runtime.get_or_load(|| async { Ok(ready()) }).await.unwrap();
    }

    #[tokio::test]
    async fn stale_health_check_cannot_evict_new_generation() {
        let runtime = EmbeddingRuntime::new();
        let old_generation = runtime.cache.generation();
        runtime.invalidate();
        let model = ready();
        runtime
            .get_or_load(|| async { Ok(model.clone()) })
            .await
            .unwrap();
        runtime.invalidate_generation(old_generation);
        assert!(Arc::ptr_eq(&runtime.current_model().unwrap(), &model));
    }

    #[tokio::test]
    async fn cancelled_load_leaves_no_failure_and_allows_retry() {
        let runtime = Arc::new(EmbeddingRuntime::new());
        let task_runtime = runtime.clone();
        let (started, ready_rx) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(async move {
            task_runtime
                .get_or_load(|| async {
                    started.send(()).unwrap();
                    std::future::pending::<Result<Arc<dyn EmbeddingPort>>>().await
                })
                .await
        });
        ready_rx.await.unwrap();
        task.abort();
        assert!(task.await.err().unwrap().is_cancelled());
        assert!(runtime.failed.lock().is_none());
        tokio::time::timeout(
            Duration::from_secs(1),
            runtime.get_or_load(|| async { Ok(ready()) }),
        )
        .await
        .unwrap()
        .unwrap();
    }

    #[tokio::test]
    async fn idle_reaper_evicts_unused_embedding_model_only_when_unreferenced_and_past_ttl() {
        let runtime = EmbeddingRuntime::new();
        let held = runtime.get_or_load(|| async { Ok(ready()) }).await.unwrap();
        let weak = Arc::downgrade(&held);

        // Freshly used: not evicted under a non-zero TTL.
        assert!(!runtime.reap_if_idle(Duration::from_secs(60)));
        assert!(runtime.current_model().is_some());

        // Past TTL, but external caller still holds `held` (strong_count > 1): must not evict.
        *runtime.last_used.lock() = Instant::now() - Duration::from_secs(120);
        assert!(!runtime.reap_if_idle(Duration::from_secs(60)));
        assert_eq!(weak.strong_count(), 2);

        // The idle window starts when it is let go.
        drop(held);
        assert_eq!(weak.strong_count(), 1);
        assert!(!runtime.reap_if_idle(Duration::from_secs(60)));

        // Once it has been unused for the window, the reaper drops the port.
        *runtime.last_used.lock() = Instant::now() - Duration::from_secs(120);
        assert!(runtime.reap_if_idle(Duration::from_secs(60)));
        assert_eq!(weak.strong_count(), 0);
        assert!(runtime.current_model().is_none());
    }

    #[tokio::test]
    async fn try_stop_if_idle_respects_in_flight_guard_and_evicts_when_idle() {
        use std::sync::atomic::AtomicBool;
        let stopped = Arc::new(AtomicBool::new(false));
        let busy = Arc::new(AtomicBool::new(true));

        struct StoppableModel {
            busy: Arc<AtomicBool>,
            stopped: Arc<AtomicBool>,
        }

        #[async_trait::async_trait]
        impl EmbeddingPort for StoppableModel {
            async fn embed_single(&self, _: &str) -> Result<Vec<f32>> {
                Ok(vec![1.0])
            }
            async fn embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
                Ok(vec![vec![1.0]; texts.len()])
            }
            fn dimension(&self) -> usize {
                1
            }
            async fn is_ready(&self) -> Result<bool> {
                Ok(!self.stopped.load(Ordering::SeqCst))
            }
            fn is_alive(&self) -> bool {
                !self.stopped.load(Ordering::SeqCst)
            }
            async fn try_stop_if_idle(&self) -> Option<(String, u64)> {
                if self.busy.load(Ordering::SeqCst) || self.stopped.swap(true, Ordering::SeqCst) {
                    return None;
                }
                Some(("test-embed".to_owned(), 256 * 1024 * 1024))
            }
        }

        let runtime = EmbeddingRuntime::new();
        let port: Arc<dyn EmbeddingPort> = Arc::new(StoppableModel {
            busy: Arc::clone(&busy),
            stopped: Arc::clone(&stopped),
        });
        runtime.get_or_load(|| async { Ok(port) }).await.unwrap();

        // Busy: must NOT stop or evict.
        assert_eq!(runtime.try_stop_if_idle().await, None);
        assert!(!stopped.load(Ordering::SeqCst));
        assert!(runtime.current_model().is_some());

        // Idle: atomically stops and evicts cached entry.
        busy.store(false, Ordering::SeqCst);
        let evicted = runtime.try_stop_if_idle().await;
        assert_eq!(evicted, Some(("test-embed".to_owned(), 256 * 1024 * 1024)));
        assert!(stopped.load(Ordering::SeqCst));
        assert!(runtime.current_model().is_none());
    }
}
