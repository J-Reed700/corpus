//! The `SettingsSideEffectsPort` the Container wires: invalidating the
//! loaded LLMs a change makes stale, the custom-tool refresh, the vault's
//! backfill and pre-flight, re-registering the source finders, search vector
//! compression / summary tier reconfiguration, and backup schedule updates.
//! Side-effect application is serialized under `apply_lock` and always re-reads
//! the latest committed settings so concurrent updates can never apply in
//! reverse order.

use std::sync::Arc;
use std::time::Duration;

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
use sourcework_core::application::ports::llm_port::InvalidationCause;
use sourcework_core::application::ports::{
    BackupSchedulerPort, CredentialsPort, SettingsRepositoryPort, SettingsSideEffectsPort,
};
use sourcework_core::shared::error::Result;
use sourcework_core::shared::persistence::Database;

/// Container-bound implementation of `SettingsSideEffectsPort`, so a
/// settings update, reset or import through any code path (Tauri command,
/// internal helper, test) invalidates the loaded LLMs it makes stale,
/// refreshes the custom-tool runtime configuration, reconfigures search/summary
/// and backup subsystems, and recomputes allowed file-read roots.
///
/// Each field is the same `Arc` that lives on Container, so this impl
/// observes the same state the rest of Container does.
pub(crate) struct ContainerSettingsSideEffects {
    /// Serializes side-effect application so concurrent settings mutations
    /// always converge onto the latest committed `SettingsDto`.
    pub(crate) apply_lock: tokio::sync::Mutex<()>,

    /// The loaded LLMs. Same `Arc` as `Container::llm_instances`.
    pub(crate) llm_instances: Arc<LlmInstances>,

    /// Function executor for refreshing custom-tool runtime config.
    pub(crate) function_executor: Arc<dyn FunctionExecutorTrait>,

    /// Settings repository for re-reading committed settings under `apply_lock`.
    pub(crate) settings_repository: Arc<dyn SettingsRepositoryPort>,

    /// Used by the vault backfill side effect.
    pub(crate) database: Database,

    /// Backfill submits through this so it shares the FIFO queue with
    /// per-note writes.
    pub(crate) vault_writer: VaultWriterHandle,

    /// Reconfigures external file watching when vault settings change.
    pub(crate) vault_watcher: VaultWatcherHandle,

    /// Follows the watched folders as the indexing and vault settings ask.
    pub(crate) watched_folders: Arc<WatchedFolders>,

    /// Re-registers its finders when the sourcing settings change. Same
    /// `Arc` as `Container::web_service`.
    pub(crate) web_service: Arc<WebService>,

    /// The keyring the keyed finders' keys are read from.
    pub(crate) credentials: Arc<dyn CredentialsPort>,

    /// The readable folders. Same `Arc` as `Container::allowed_roots`.
    pub(crate) allowed_roots: Arc<AllowedRoots>,

    /// Runtime vector index for live compression reconfiguration.
    pub(crate) runtime_index: Arc<RuntimeVectorIndex>,

    /// Search query cache invalidated when search vector layout changes.
    pub(crate) query_cache: Arc<QueryCache>,

    /// Summary tier toggled when `search.summary_index_enabled` changes.
    pub(crate) summary_tier: Arc<SummaryTier>,

    /// App handle for re-registering the summary tier hook when enabled.
    pub(crate) app_handle: Option<tauri::AppHandle>,

    /// Backup scheduler started/stopped when backup settings change.
    pub(crate) backup_scheduler: Arc<dyn BackupSchedulerPort>,
}

fn parse_backup_schedule_interval(schedule: &str) -> Option<Duration> {
    match schedule.to_lowercase().as_str() {
        "hourly" => Some(Duration::from_secs(60 * 60)),
        "daily" => Some(Duration::from_secs(60 * 60 * 24)),
        "weekly" => Some(Duration::from_secs(60 * 60 * 24 * 7)),
        "monthly" => Some(Duration::from_secs(60 * 60 * 24 * 30)),
        _ => None,
    }
}

#[async_trait::async_trait]
impl SettingsSideEffectsPort for ContainerSettingsSideEffects {
    async fn check_vault_enable(&self, vault_path: &str) -> Result<()> {
        crate::features::vault::preflight::check_vault_root(vault_path).await
    }

    async fn on_settings_updated(
        &self,
        category: Option<sourcework_core::application::contracts::settings::SettingsCategory>,
        hints: sourcework_core::application::ports::settings_side_effects_port::SettingsTransitionHints,
    ) {
        use sourcework_core::application::contracts::settings::SettingsCategory;

        // Serialize side-effect application so concurrent updates cannot
        // overwrite `allowed_roots`, `custom_tools`, search compression, or
        // backup schedules in reverse commit order.
        let _apply = self.apply_lock.lock().await;

        // Submit through the writer queue so backfill shares the FIFO
        // with per-note writes and can't race fresh edits.
        if hints.vault_just_enabled {
            match self.settings_repository.get_all().await {
                Ok(settings) => {
                    if let Some(vault_root) = crate::features::vault::writeback::resolve_vault_root(
                        &settings.vault.vault_path,
                    ) {
                        tracing::info!(
                            vault_root = %vault_root.display(),
                            "Vault enabled — enqueueing one-shot backfill"
                        );
                        if let Err(error) = self.vault_writer.enqueue_backfill(&self.database).await
                        {
                            tracing::warn!(%error, "Could not persist vault backfill intent");
                        }
                    } else {
                        tracing::warn!(
                            "Vault enabled but vault root could not be resolved — skipping backfill"
                        );
                    }
                }
                Err(e) => tracing::warn!(
                    error = %e,
                    "Vault enabled but settings re-read failed — skipping backfill"
                ),
            }
        }

        if matches!(
            category,
            Some(SettingsCategory::Indexing) | Some(SettingsCategory::Vault) | None
        ) {
            if let Err(e) = self.allowed_roots.refresh().await {
                tracing::warn!(
                    error = %e,
                    "failed to refresh file-access allowed roots after settings update"
                );
            }
            self.watched_folders.reconfigure().await;
        }

        if matches!(category, Some(SettingsCategory::Vault) | None) {
            self.vault_watcher.reconfigure().await;
        }

        // Finder switches, the SearXNG instance, the contact and the archive
        // switch take effect from the next search, with no restart.
        if matches!(category, Some(SettingsCategory::Sourcing) | None) {
            crate::features::web::sources::reload(
                &self.web_service,
                self.settings_repository.as_ref(),
                self.credentials.as_ref(),
            )
            .await;
        }

        // Search settings (`summary_index_enabled`, `vector_index_compression`):
        // update the live summary tier and vector index layout without restart.
        if matches!(category, Some(SettingsCategory::Search) | None) {
            match self.settings_repository.get_all().await {
                Ok(settings) => {
                    match self
                        .runtime_index
                        .reconfigure_compression(&settings.search)
                        .await
                    {
                        Ok(true) => {
                            self.query_cache.invalidate_corpus();
                            tracing::info!(
                                "Reconfigured vector index compression and invalidated query cache"
                            );
                        }
                        Ok(false) => {}
                        Err(error) => {
                            tracing::warn!(
                                %error,
                                "Failed to reconfigure vector index compression after search settings update"
                            );
                        }
                    }
                    let summary_enabled = settings.search.summary_index_enabled;
                    if let Some(app) = self.app_handle.clone() {
                        if let Err(error) =
                            crate::features::summaries::di::register(app, summary_enabled).await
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
                Err(error) => {
                    tracing::warn!(
                        %error,
                        "Failed to re-read search settings for side-effect notification"
                    );
                }
            }
        }

        // Backup schedule settings (`auto_backup_enabled`, `backup_frequency`):
        // start, reschedule, or stop the live backup scheduler.
        if matches!(category, Some(SettingsCategory::Backup) | None) {
            match self.settings_repository.get_all().await {
                Ok(settings) => {
                    if settings.backup.auto_backup_enabled {
                        if let Some(interval) =
                            parse_backup_schedule_interval(&settings.backup.backup_frequency)
                        {
                            if let Err(error) = self.backup_scheduler.start(interval).await {
                                tracing::warn!(
                                    %error,
                                    frequency = %settings.backup.backup_frequency,
                                    "Failed to update backup scheduler after backup settings change"
                                );
                            }
                        } else {
                            tracing::warn!(
                                frequency = %settings.backup.backup_frequency,
                                "Ignoring unrecognized backup frequency during side-effect update"
                            );
                        }
                    } else if let Err(error) = self.backup_scheduler.stop().await {
                        tracing::warn!(
                            %error,
                            "Failed to stop backup scheduler after disabling auto-backup"
                        );
                    }
                }
                Err(error) => {
                    tracing::warn!(
                        %error,
                        "Failed to re-read backup settings for scheduler update"
                    );
                }
            }
        }

        // Only LLM settings (or a global / no-category mutation, which could
        // touch anything) reach a loaded model; a search-config change must
        // not cost the next chat turn a reload.
        let touched_llm = matches!(category, Some(SettingsCategory::Llm) | None);

        if touched_llm {
            // Re-read what was written; compare it with what was there, so
            // only the models whose client or server it changes are dropped.
            // Best-effort: log but don't fail.
            match self.settings_repository.get_all().await {
                Ok(settings) => {
                    if let Some(previous) = &hints.previous_llm {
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
                            previous: hints.previous_llm.map(Box::new),
                            current: Some(Box::new(settings.llm.clone())),
                        });
                    let custom_tool_map: std::collections::HashMap<
                        String,
                        sourcework_core::application::contracts::settings::CustomToolSettingsDto,
                    > = settings
                        .llm
                        .custom_tools
                        .into_iter()
                        .filter(|tool| tool.enabled)
                        .map(|tool| (tool.name.clone(), tool))
                        .collect();
                    self.function_executor.set_custom_tools(custom_tool_map);
                }
                Err(error) => {
                    // Unread, the change cannot be compared: every loaded
                    // model may be stale.
                    self.llm_instances
                        .invalidate(&InvalidationCause::SettingsChanged {
                            previous: hints.previous_llm.map(Box::new),
                            current: None,
                        });
                    tracing::warn!(
                        "Failed to refresh custom tools after settings update; \
                         keeping previous configuration: {error}"
                    );
                }
            }
        }
    }
}
