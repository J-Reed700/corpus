use super::*;
use sourcework_core::application::contracts::settings::{
    SettingsDto, VectorIndexCompressionModeDto, VectorQuantizationDto,
};
use sourcework_core::application::ports::MockSettingsRepository;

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

struct TestEmbedder {
    identity: String,
    model_id: Option<String>,
    dim: usize,
}

#[async_trait::async_trait]
impl EmbeddingPort for TestEmbedder {
    async fn embed_single(&self, _: &str) -> Result<Vec<f32>> {
        Ok(vec![1.0; self.dim])
    }
    async fn embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        Ok(vec![vec![1.0; self.dim]; texts.len()])
    }
    fn model_identity(&self) -> String {
        self.identity.clone()
    }
    fn model_id(&self) -> Option<&str> {
        self.model_id.as_deref()
    }
    fn dimension(&self) -> usize {
        self.dim
    }
    async fn is_ready(&self) -> Result<bool> {
        Ok(true)
    }
}

#[tokio::test]
async fn unbind_clears_identity_readiness_and_reports_no_model() {
    let dir = tempfile::tempdir().unwrap();
    let pool = sourcework_core::shared::testing::sqlite::migrated_in_memory()
        .await
        .unwrap();
    let db = Database::new(pool);
    let initial = Arc::new(
        USearchVectorIndex::with_compression(4, None, VectorIndexCompression::None).unwrap(),
    );
    let index = RuntimeVectorIndex::new(
        initial,
        Some("model-a:v1".to_owned()),
        dir.path().join("usearch_index.usearch"),
        VectorIndexCompression::None,
        None,
        db,
        Arc::new(BackgroundTasks::default()),
    );
    assert!(index.is_ready());
    assert_eq!(index.identity().as_deref(), Some("model-a:v1"));

    index.unbind().await.unwrap();

    assert!(!index.is_ready());
    assert_eq!(index.identity(), None);
    assert!(index.persistence().is_none());
    let err = index.wait_until_ready().await.unwrap_err();
    assert!(matches!(err, AppError::ServiceNotAvailable(_)));
}

#[tokio::test]
async fn hot_switch_resolves_compression_per_model_instead_of_reusing_boot_compression() {
    let dir = tempfile::tempdir().unwrap();
    let pool = sourcework_core::shared::testing::sqlite::migrated_in_memory()
        .await
        .unwrap();
    let db = Database::new(pool);

    // Enable Matryoshka truncation to 256 dims in settings.
    let mut settings = SettingsDto::default();
    settings.search.vector_index_compression.mode = VectorIndexCompressionModeDto::Truncated;
    settings.search.vector_index_compression.dims = 256;
    settings.search.vector_index_compression.quantization = VectorQuantizationDto::I8;
    let settings_repo: Arc<dyn SettingsRepositoryPort> =
        Arc::new(MockSettingsRepository::with_settings(settings));

    // Boot with a Matryoshka-capable 1024-dim model (truncated to 256 i8).
    let boot_compression = VectorIndexCompression::truncated(256, VectorQuantization::I8);
    let initial = Arc::new(
        USearchVectorIndex::with_compression(1024, None, boot_compression.clone()).unwrap(),
    );
    let runtime = RuntimeVectorIndex::new(
        initial,
        Some("matryoshka-a:v1".to_owned()),
        dir.path().join("usearch_index.usearch"),
        boot_compression,
        None,
        db,
        Arc::new(BackgroundTasks::default()),
    )
    .with_settings_repo(settings_repo);

    // Hot-switch to a non-Matryoshka 128-dim model: reusing the boot-time
    // 256-dim truncation would fail validation; per-model resolution must fall
    // back to `VectorIndexCompression::None` and bind cleanly.
    let model_b = TestEmbedder {
        identity: "non-matryoshka-b:v1".to_owned(),
        model_id: Some("some-local-non-matryoshka".to_owned()),
        dim: 128,
    };
    runtime.bind_first(&model_b).await.unwrap();

    assert!(runtime.is_ready());
    assert_eq!(runtime.identity().as_deref(), Some("non-matryoshka-b:v1"));
    assert_eq!(runtime.dimension(), 128);
    assert_eq!(
        runtime.slot.read().compression,
        VectorIndexCompression::None
    );
}

#[tokio::test]
async fn reconfigure_compression_rebinds_ready_matryoshka_index_when_settings_change() {
    let dir = tempfile::tempdir().unwrap();
    let pool = sourcework_core::shared::testing::sqlite::migrated_in_memory()
        .await
        .unwrap();
    let db = Database::new(pool);

    let settings_repo: Arc<dyn SettingsRepositoryPort> = Arc::new(MockSettingsRepository::new());
    let initial = Arc::new(
        USearchVectorIndex::with_compression(1024, None, VectorIndexCompression::None).unwrap(),
    );
    let runtime = RuntimeVectorIndex::new(
        initial,
        None,
        dir.path().join("usearch_index.usearch"),
        VectorIndexCompression::None,
        None,
        db,
        Arc::new(BackgroundTasks::default()),
    )
    .with_settings_repo(settings_repo);

    let matryoshka = TestEmbedder {
        identity: "qwen3-embed:v1".to_owned(),
        model_id: Some("qwen3-embedding-0.6b".to_owned()),
        dim: 1024,
    };
    runtime.bind_first(&matryoshka).await.unwrap();
    assert_eq!(
        runtime.slot.read().compression,
        VectorIndexCompression::None
    );

    let mut next_search = SearchSettingsDto::default();
    next_search.vector_index_compression.mode = VectorIndexCompressionModeDto::Truncated;
    next_search.vector_index_compression.dims = 256;
    next_search.vector_index_compression.quantization = VectorQuantizationDto::I8;

    let changed = runtime.reconfigure_compression(&next_search).await.unwrap();
    assert!(changed);
    assert_eq!(
        runtime.slot.read().compression,
        VectorIndexCompression::truncated(256, VectorQuantization::I8)
    );
    // Calling again with identical settings is a no-op.
    assert!(!runtime.reconfigure_compression(&next_search).await.unwrap());
}

/// Two models chosen in quick succession: the first one's slow preparation must
/// not put its index back over the second's.
#[tokio::test]
async fn a_model_superseded_while_it_was_prepared_does_not_take_the_index() {
    let dir = tempfile::tempdir().unwrap();
    let pool = sourcework_core::shared::testing::sqlite::migrated_in_memory()
        .await
        .unwrap();
    let initial = Arc::new(
        USearchVectorIndex::with_compression(4, None, VectorIndexCompression::None).unwrap(),
    );
    let index = Arc::new(RuntimeVectorIndex::new(
        initial,
        None,
        dir.path().join("usearch_index.usearch"),
        VectorIndexCompression::None,
        None,
        Database::new(pool),
        Arc::new(BackgroundTasks::default()),
    ));
    let model = |identity: &str| TestEmbedder {
        identity: identity.to_owned(),
        model_id: None,
        dim: 4,
    };

    let preparing = index.prepare_lock.lock().await;
    let first = tokio::spawn({
        let (index, model) = (Arc::clone(&index), model("first:v1"));
        async move { index.bind_first(&model).await }
    });
    while !index.wants("first:v1") {
        tokio::task::yield_now().await;
    }
    let second = tokio::spawn({
        let (index, model) = (Arc::clone(&index), model("second:v1"));
        async move { index.bind_first(&model).await }
    });
    while !index.wants("second:v1") {
        tokio::task::yield_now().await;
    }
    drop(preparing);

    assert!(matches!(first.await.unwrap(), Err(AppError::Cancelled(_))));
    second.await.unwrap().unwrap();
    assert_eq!(index.identity().as_deref(), Some("second:v1"));
    assert!(index.is_ready());
}
