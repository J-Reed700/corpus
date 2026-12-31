//! The `SettingsSideEffectsPort` the Container wires, composed from an ordered
//! list of [`SettingsObserver`] plugins so new settings-reactive subsystems can
//! register without editing a central dispatch switch (OCP).
//!
//! Side-effect application is serialized under `apply_lock` and reads the
//! latest committed settings once under the lock so concurrent updates can
//! never apply in reverse order.

use std::sync::Arc;

use crate::features::backup::use_cases::StartupAutoBackupUseCase;
use crate::features::function_calling::FunctionExecutorTrait;
use crate::features::indexing::watched_folders::WatchedFolders;
use crate::features::llm::instances::LlmInstances;
use crate::features::search::engine::vector_search::runtime_index::RuntimeVectorIndex;
use crate::features::search::query_cache::QueryCache;
use crate::features::summaries::di::SummaryTier;
use crate::features::vault::watcher::VaultWatcherHandle;
use crate::features::vault::writeback::VaultWriterHandle;
use crate::features::web::services::web::WebService;
use crate::interfaces::di::allowed_roots::AllowedRoots;
use sourcework_core::application::contracts::settings::{SettingsCategory, SettingsDto};
use sourcework_core::application::ports::llm_port::InvalidationCause;
use sourcework_core::application::ports::settings_side_effects_port::SettingsTransitionHints;
use sourcework_core::application::ports::{
    CredentialsPort, SettingsRepositoryPort, SettingsSideEffectsPort,
};
use sourcework_core::shared::error::Result;
use sourcework_core::shared::runtime::background::BackgroundTasks;
use sourcework_runtime::persistence::Database;

/// Committed settings update event dispatched to each matching [`SettingsObserver`]
/// while [`ContainerSettingsSideEffects::apply_lock`] is held.
pub(crate) struct SettingsUpdateEvent<'a> {
    pub(crate) hints: &'a SettingsTransitionHints,
    /// Latest committed settings re-read under `apply_lock`, or `None` if the
    /// repository read failed.
    pub(crate) settings: Option<&'a SettingsDto>,
}

/// Extension point for runtime subsystems that react to committed settings
/// updates.
#[async_trait::async_trait]
pub(crate) trait SettingsObserver: Send + Sync {
    /// Whether this observer should run for a mutation to `category` and `hints`.
    fn handles(&self, category: Option<SettingsCategory>, hints: &SettingsTransitionHints) -> bool;

    /// Apply side effects for the committed settings update.
    async fn on_settings_updated(&self, event: &SettingsUpdateEvent<'_>);
}

/// Container-bound implementation of `SettingsSideEffectsPort` backed by an
/// ordered list of [`SettingsObserver`] listeners.
pub(crate) struct ContainerSettingsSideEffects {
    /// Serializes side-effect application so concurrent settings mutations
    /// always converge onto the latest committed `SettingsDto`.
    apply_lock: tokio::sync::Mutex<()>,
    /// Settings repository for re-reading committed settings under `apply_lock`.
    settings_repository: Arc<dyn SettingsRepositoryPort>,
    /// Registered runtime observers invoked in order on matching updates.
    observers: Vec<Arc<dyn SettingsObserver>>,
}

impl ContainerSettingsSideEffects {
    pub(crate) fn new(settings_repository: Arc<dyn SettingsRepositoryPort>) -> Self {
        Self {
            apply_lock: tokio::sync::Mutex::new(()),
            settings_repository,
            observers: Vec::new(),
        }
    }

    pub(crate) fn with_observer(mut self, observer: Arc<dyn SettingsObserver>) -> Self {
        self.observers.push(observer);
        self
    }
}

#[async_trait::async_trait]
impl SettingsSideEffectsPort for ContainerSettingsSideEffects {
    async fn check_vault_enable(&self, vault_path: &str) -> Result<()> {
        crate::features::vault::preflight::check_vault_root(vault_path).await
    }

    async fn on_settings_updated(
        &self,
        category: Option<SettingsCategory>,
        hints: SettingsTransitionHints,
    ) {
        // Serialize side-effect application so concurrent updates cannot
        // overwrite `allowed_roots`, `custom_tools`, search compression, or
        // backup schedules in reverse commit order.
        let _apply = self.apply_lock.lock().await;

        let active: Vec<&Arc<dyn SettingsObserver>> = self
            .observers
            .iter()
            .filter(|observer| observer.handles(category, &hints))
            .collect();

        if active.is_empty() {
            return;
        }

        let settings = match self.settings_repository.get_all().await {
            Ok(settings) => Some(settings),
            Err(error) => {
                tracing::warn!(
                    %error,
                    "Failed to re-read committed settings for side-effect observers"
                );
                None
            }
        };

        let event = SettingsUpdateEvent {
            hints: &hints,
            settings: settings.as_ref(),
        };

        for observer in active {
            observer.on_settings_updated(&event).await;
        }
    }
}

/// Enqueues a one-shot vault backfill when vault sync transitions from disabled
/// to enabled.
pub(crate) struct VaultBackfillObserver {
    pub(crate) database: Database,
    pub(crate) vault_writer: VaultWriterHandle,
}

#[async_trait::async_trait]
impl SettingsObserver for VaultBackfillObserver {
    fn handles(
        &self,
        _category: Option<SettingsCategory>,
        hints: &SettingsTransitionHints,
    ) -> bool {
        hints.vault_just_enabled
    }

    async fn on_settings_updated(&self, event: &SettingsUpdateEvent<'_>) {
        // Submit through the writer queue so backfill shares the FIFO
        // with per-note writes and can't race fresh edits.
        let Some(settings) = event.settings else {
            tracing::warn!("Vault enabled but settings re-read failed — skipping backfill");
            return;
        };
        if let Some(vault_root) =
            crate::features::vault::writeback::resolve_vault_root(&settings.vault.vault_path)
        {
            tracing::info!(
                vault_root = %vault_root.display(),
                "Vault enabled — enqueueing one-shot backfill"
            );
            if let Err(error) = self.vault_writer.enqueue_backfill(&self.database).await {
                tracing::warn!(%error, "Could not persist vault backfill intent");
            }
        } else {
            tracing::warn!(
                "Vault enabled but vault root could not be resolved — skipping backfill"
            );
        }
    }
}

/// Refreshes allowed file-read roots and watched folders on indexing/vault
/// settings changes.
pub(crate) struct FileAccessAndWatchObserver {
    pub(crate) allowed_roots: Arc<AllowedRoots>,
    pub(crate) watched_folders: Arc<WatchedFolders>,
}

#[async_trait::async_trait]
impl SettingsObserver for FileAccessAndWatchObserver {
    fn handles(
        &self,
        category: Option<SettingsCategory>,
        _hints: &SettingsTransitionHints,
    ) -> bool {
        matches!(
            category,
            Some(SettingsCategory::Indexing) | Some(SettingsCategory::Vault) | None
        )
    }

    async fn on_settings_updated(&self, _event: &SettingsUpdateEvent<'_>) {
        if let Err(e) = self.allowed_roots.refresh().await {
            tracing::warn!(
                error = %e,
                "failed to refresh file-access allowed roots after settings update"
            );
        }
        self.watched_folders.reconfigure().await;
    }
}

/// Reconfigures the external vault file watcher when vault settings change.
pub(crate) struct VaultWatcherObserver {
    pub(crate) vault_watcher: VaultWatcherHandle,
}

#[async_trait::async_trait]
impl SettingsObserver for VaultWatcherObserver {
    fn handles(
        &self,
        category: Option<SettingsCategory>,
        _hints: &SettingsTransitionHints,
    ) -> bool {
        matches!(category, Some(SettingsCategory::Vault) | None)
    }

    async fn on_settings_updated(&self, _event: &SettingsUpdateEvent<'_>) {
        self.vault_watcher.reconfigure().await;
    }
}

/// Re-registers web source finders when sourcing settings change.
pub(crate) struct WebSourcesObserver {
    pub(crate) web_service: Arc<WebService>,
    pub(crate) settings_repository: Arc<dyn SettingsRepositoryPort>,
    pub(crate) credentials: Arc<dyn CredentialsPort>,
}

#[async_trait::async_trait]
impl SettingsObserver for WebSourcesObserver {
    fn handles(
        &self,
        category: Option<SettingsCategory>,
        _hints: &SettingsTransitionHints,
    ) -> bool {
        matches!(category, Some(SettingsCategory::Sourcing) | None)
    }

    async fn on_settings_updated(&self, _event: &SettingsUpdateEvent<'_>) {
        // Finder switches, the SearXNG instance, the contact and the archive
        // switch take effect from the next search, with no restart.
        crate::features::web::sources::reload(
            &self.web_service,
            self.settings_repository.as_ref(),
            self.credentials.as_ref(),
        )
        .await;
    }
}

/// Reconfigures vector index compression in the background, invalidates query
/// cache on layout changes, and toggles the live summary tier when search
/// settings change.
pub(crate) struct SearchAndSummaryObserver {
    pub(crate) settings_repository: Arc<dyn SettingsRepositoryPort>,
    pub(crate) runtime_index: Arc<RuntimeVectorIndex>,
    pub(crate) query_cache: Arc<QueryCache>,
    pub(crate) summary_tier: Arc<SummaryTier>,
    pub(crate) app_handle: Option<tauri::AppHandle>,
    pub(crate) background: Arc<BackgroundTasks>,
    pub(crate) compression_turn: Arc<tokio::sync::Mutex<()>>,
}

impl SearchAndSummaryObserver {
    /// Rebuild the vector index in the compression the settings ask for.
    ///
    /// In the background: a rebuild reads every stored vector and waits for
    /// running imports to pause, which saving a setting must not. One runs at
    /// a time and reads the settings when its turn comes, so the last change
    /// wins.
    fn reconfigure_compression(&self) {
        let turn = Arc::clone(&self.compression_turn);
        let settings_repository = Arc::clone(&self.settings_repository);
        let runtime_index = Arc::clone(&self.runtime_index);
        let query_cache = Arc::clone(&self.query_cache);
        self.background.spawn(async move {
            let _turn = turn.lock().await;
            let rebuilt = match settings_repository.get_all().await {
                Ok(settings) => {
                    runtime_index
                        .reconfigure_compression(&settings.search)
                        .await
                }
                Err(error) => Err(error),
            };
            match rebuilt {
                Ok(true) => {
                    query_cache.invalidate_corpus();
                    tracing::info!(
                        "Reconfigured vector index compression and invalidated query cache"
                    );
                }
                Ok(false) => {}
                Err(error) => tracing::warn!(
                    %error,
                    "Failed to reconfigure vector index compression after search settings update"
                ),
            }
        });
    }
}

#[async_trait::async_trait]
impl SettingsObserver for SearchAndSummaryObserver {
    fn handles(
        &self,
        category: Option<SettingsCategory>,
        _hints: &SettingsTransitionHints,
    ) -> bool {
        matches!(category, Some(SettingsCategory::Search) | None)
    }

    async fn on_settings_updated(&self, event: &SettingsUpdateEvent<'_>) {
        self.reconfigure_compression();
        let Some(settings) = event.settings else {
            return;
        };
        let summary_enabled = settings.search.summary_index_enabled;
        if let Some(app) = self.app_handle.clone() {
            if let Err(error) = crate::features::summaries::di::register(app, summary_enabled).await
            {
                tracing::warn!(
                    %error,
                    enabled = summary_enabled,
                    "Failed to reconfigure summary tier after search settings update"
                );
            }
        } else if !summary_enabled {
            if let Err(error) = self.summary_tier.flush_all().await {
                tracing::warn!(
                    %error,
                    "Failed to flush summary indexes before clearing hook"
                );
            }
            self.summary_tier.trigger().clear_post_index_hook();
        }
    }
}

/// Starts, reschedules, or stops the live backup ticker via
/// [`StartupAutoBackupUseCase`] when backup settings change so turning local
/// backup off preserves any active off-device archive schedule.
pub(crate) struct BackupScheduleObserver {
    pub(crate) backup_schedule: Arc<StartupAutoBackupUseCase>,
}

#[async_trait::async_trait]
impl SettingsObserver for BackupScheduleObserver {
    fn handles(
        &self,
        category: Option<SettingsCategory>,
        _hints: &SettingsTransitionHints,
    ) -> bool {
        matches!(category, Some(SettingsCategory::Backup) | None)
    }

    async fn on_settings_updated(&self, _event: &SettingsUpdateEvent<'_>) {
        if let Err(error) = self.backup_schedule.execute().await {
            tracing::warn!(
                %error,
                "Failed to update the backup schedule after a backup settings change"
            );
        }
    }
}

/// Invalidates stale loaded LLM instances and refreshes custom tools when LLM
/// settings change.
pub(crate) struct LlmAndCustomToolsObserver {
    pub(crate) llm_instances: Arc<LlmInstances>,
    pub(crate) function_executor: Arc<dyn FunctionExecutorTrait>,
}

#[async_trait::async_trait]
impl SettingsObserver for LlmAndCustomToolsObserver {
    fn handles(
        &self,
        category: Option<SettingsCategory>,
        _hints: &SettingsTransitionHints,
    ) -> bool {
        // Only LLM settings (or a global / no-category mutation, which could
        // touch anything) reach a loaded model; a search-config change must
        // not cost the next chat turn a reload.
        matches!(category, Some(SettingsCategory::Llm) | None)
    }

    async fn on_settings_updated(&self, event: &SettingsUpdateEvent<'_>) {
        match event.settings {
            Some(settings) => {
                if let Some(previous) = &event.hints.previous_llm {
                    if previous.learning_model != settings.llm.learning_model {
                        tracing::info!(
                            from = ?previous.learning_model.as_ref().map(ToString::to_string),
                            to = ?settings.llm.learning_model.as_ref().map(ToString::to_string),
                            "settings.learning_model_set"
                        );
                    }
                }
                self.llm_instances
                    .invalidate(&InvalidationCause::SettingsChanged {
                        previous: event.hints.previous_llm.clone().map(Box::new),
                        current: Some(Box::new(settings.llm.clone())),
                    });
                let custom_tool_map: std::collections::HashMap<
                    String,
                    sourcework_core::application::contracts::settings::CustomToolSettingsDto,
                > = settings
                    .llm
                    .custom_tools
                    .iter()
                    .filter(|tool| tool.enabled)
                    .map(|tool| (tool.name.clone(), tool.clone()))
                    .collect();
                self.function_executor.set_custom_tools(custom_tool_map);
            }
            None => {
                // Unread, the change cannot be compared: every loaded model may be stale.
                self.llm_instances
                    .invalidate(&InvalidationCause::SettingsChanged {
                        previous: event.hints.previous_llm.clone().map(Box::new),
                        current: None,
                    });
                tracing::warn!(
                    "Failed to refresh custom tools after settings update; \
                     keeping previous configuration"
                );
            }
        }
    }
}
