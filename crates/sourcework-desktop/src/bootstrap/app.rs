//! The app's startup sequence.

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;

use tauri::{AppHandle, Manager};
use tokio_util::sync::CancellationToken;

use super::idle_maintenance::{spawn_idle_maintenance, ActiveModelSpace, IdleMaintenanceContext};
use super::startup_reconciliation::{settle_before_workers, start_in_background};
use crate::features::backup::archive::sweep_backup_scratch;
use crate::features::download::commands::DownloadCommandState;
use crate::features::download::download_repository::{
    DownloadRepository, SqliteDownloadRepository,
};
use crate::features::embedding::commands::EmbeddingState;
use crate::features::hub::di::{app_indexer, maybe_auto_start_in_app_host};
use crate::features::hub::runtime_host::HubHostController;
use crate::infrastructure::setup::{setup_app_directories, setup_database, setup_model_directory};
use crate::interfaces::di::Container;
use sourcework_core::application::ports::SettingsRepositoryPort;
use sourcework_core::shared::error::AppError;
use sourcework_core::shared::runtime::background::BackgroundTasks;

/// A startup failure, with the dialog title the user sees before the process exits.
struct StartupFailure {
    title: &'static str,
    message: String,
}

impl StartupFailure {
    fn setup(error: AppError) -> Self {
        Self {
            title: "Application Setup Failed",
            message: error.to_string(),
        }
    }

    fn initialization(error: AppError) -> Self {
        Self {
            title: "Application Initialization Failed",
            message: error.to_string(),
        }
    }
}

/// Start the app: open its library, build the container, register managed state,
/// and hand non-critical startup sweeps off to background tasks so the window
/// paints without blocking on backup sweeps, reconciliation, or Hub auto-start.
///
/// # Failure
///
/// Does not return on failure. Tauri turns a setup-hook `Err` into a panic
/// inside a macOS callback that cannot unwind, so the process would abort with
/// a crash report. Instead the failure is logged, then shown in a dialog that
/// blocks until dismissed, then the shared shutdown sequence runs and the
/// process exits with status 1. `AppHandle::exit(1)` is not an option: the
/// runtime reports any requested exit as status 0, and the run-event handler
/// reads renderer-shutdown state that only a successful startup installs.
#[tracing::instrument(skip(app))]
pub fn initialize_app(app: &mut tauri::App) {
    let app_handle = app.handle().clone();

    let result = tauri::async_runtime::block_on(Box::pin(initialize_app_async(app_handle.clone())));

    if let Err(failure) = result {
        give_up(&app_handle, &failure);
    }

    tracing::info!("Application initialization complete");
}

/// Ends a start that failed before the app had a window, as [`initialize_app`]
/// does.
pub fn refuse_to_start(app: &AppHandle, error: AppError) -> ! {
    give_up(app, &StartupFailure::setup(error))
}

fn give_up(app: &AppHandle, failure: &StartupFailure) -> ! {
    tracing::error!(error = %failure.message, "{}", failure.title);
    super::show_error_dialog(app, failure.title, &failure.message);
    super::graceful_shutdown(app);
    std::process::exit(1);
}

/// Synchronous pre-paint critical path: only what Tauri IPC commands, shutdown
/// tracking, and the initial window render strictly require before returning
/// from `setup()`.
///
/// The three independent pre-paint setup tasks (`refresh_allowed_roots`,
/// `settle_before_workers`, and `register_hub_uplink`) execute concurrently so
/// initial file-read IPC, download reconciliation, `BackgroundWorkers`
/// registration, and `HubSpokeTriggerPort` installation are all settled before
/// `setup()` returns. Non-critical work (`sweep_backup_scratch` + auto-backup
/// scheduler, `start_in_background` sweeps, `maybe_auto_start_in_app_host`, and
/// summary tier registration) runs asynchronously on [`BackgroundTasks`] once
/// the container and feature states are managed, cancelling cleanly on shutdown.
#[tracing::instrument(skip(app_handle))]
async fn initialize_app_async(app_handle: AppHandle) -> Result<(), StartupFailure> {
    let background = Arc::new(BackgroundTasks::default());
    app_handle.manage(Arc::clone(&background));
    app_handle.manage(background.token());

    let directories = claim_directories(&app_handle).map_err(StartupFailure::setup)?;
    let container = open_container(&app_handle, directories.data, &background)
        .await
        .map_err(StartupFailure::initialization)?;

    let downloads: Arc<dyn DownloadRepository> =
        Arc::new(SqliteDownloadRepository::new(container.database().clone()));
    let download_manager = container.download_manager().map_err(|error| {
        StartupFailure::initialization(error.with_context("Failed to get shared download manager"))
    })?;

    // Run independent pre-paint invariants concurrently:
    // - widen file-access allowed roots before webview IPC opens vault/indexed docs
    // - settle ownership sweep gate & stale downloads before download listeners/IPC
    // - register Hub spoke uplink jobs so HubSpokeTriggerPort is live immediately
    tokio::join!(
        async {
            if let Err(error) = container.refresh_allowed_roots().await {
                tracing::warn!(%error, "failed to compute file-access allowed roots");
            }
        },
        settle_before_workers(&container, &downloads),
        register_hub_uplink(&app_handle, &container, &background),
    );

    // Start download listeners synchronously after `settle_before_workers` so
    // `BackgroundWorkers` is always registered before `DownloadCommandState`
    // accepts IPC or `graceful_shutdown` inspects `BackgroundWorkers`.
    super::downloads::start(
        &app_handle,
        &container,
        Arc::clone(&downloads),
        &download_manager,
        &background,
    );
    start_idle_maintenance(&container, &background);

    let embedding_state = EmbeddingState::new(container.embedding_runtime().clone());
    crate::interfaces::di::states::manage_feature_states(&app_handle, &container);
    app_handle.manage(container);
    app_handle.manage(embedding_state);
    app_handle.manage(DownloadCommandState::new(download_manager));

    // Prewarm strictly after `app_handle.manage(container)` so its background
    // task always observes `try_state::<Container>() == Some(...)`.
    if let Some(container) = app_handle.try_state::<Container>() {
        container.prewarm_embedding_model(app_handle.clone());
    } else {
        tracing::warn!("prewarm: Container missing from Tauri state immediately after manage()");
    }

    spawn_deferred_startup(app_handle, downloads, directories.models, background);

    Ok(())
}

/// Launch non-blocking post-paint startup tasks on `background`, honoring
/// shutdown cancellation (`background.token()`) and preserving exact phase
/// ordering invariants within each task.
fn spawn_deferred_startup(
    app_handle: AppHandle,
    downloads: Arc<dyn DownloadRepository>,
    models_dir: PathBuf,
    background: Arc<BackgroundTasks>,
) {
    // 1. Sweep stale unencrypted backup scratch dirs BEFORE starting the
    //    auto-backup scheduler so new scratch dirs are never raced.
    {
        let app_handle = app_handle.clone();
        let cancel = background.token();
        background.spawn(async move {
            run_if_active(&cancel, async {
                let Some(container) = app_handle.try_state::<Container>() else {
                    return;
                };
                start_backups(&container, &cancel).await;
            })
            .await;
        });
    }

    // 2. Launch background reconciliation sweeps (model files, library GC,
    //    orphaned attachments, stuck turns) now that `settle_before_workers`
    //    has already settled the ownership gate synchronously.
    {
        let app_handle = app_handle.clone();
        let bg = Arc::clone(&background);
        let cancel = background.token();
        background.spawn(async move {
            run_if_active(&cancel, async {
                let Some(container) = app_handle.try_state::<Container>() else {
                    return;
                };
                start_in_background(&container, downloads, models_dir, &bg);
            })
            .await;
        });
    }

    // 3. Auto-start the optional in-app Memory Hub host if configured.
    {
        let app_handle = app_handle.clone();
        let cancel = background.token();
        background.spawn(async move {
            run_if_active(&cancel, async {
                if let (Some(hub_state), Some(controller)) = (
                    app_handle.try_state::<crate::interfaces::di::states::HubState>(),
                    app_handle.try_state::<HubHostController>(),
                ) {
                    maybe_auto_start_in_app_host(&hub_state, &controller).await;
                }
            })
            .await;
        });
    }

    // 4. Register the document summary tier once settings are read.
    {
        let cancel = background.token();
        background.spawn(async move {
            run_if_active(&cancel, async {
                let Some(container) = app_handle.try_state::<Container>() else {
                    return;
                };
                let summaries_enabled =
                    read_summary_tier_flag(container.settings_repository().as_ref()).await;
                if cancel.is_cancelled() {
                    return;
                }
                if let Err(error) =
                    crate::features::summaries::di::register(app_handle.clone(), summaries_enabled)
                        .await
                {
                    tracing::warn!(%error, "Could not enable the document summary tier");
                }
            })
            .await;
        });
    }
}

/// Runs `work` only when `cancel` has not already fired.
async fn run_if_active(cancel: &CancellationToken, work: impl Future<Output = ()>) -> bool {
    if cancel.is_cancelled() {
        return false;
    }
    work.await;
    true
}

/// Where this app keeps its library and its models.
struct AppDirectories {
    data: PathBuf,
    models: PathBuf,
}

/// Create the app's directories and take the library's cross-process lock. The
/// lock comes before anything opens or migrates `sourcework.db`, so a running
/// `sourcework-hub` or another desktop process cannot share the file.
fn claim_directories(app_handle: &AppHandle) -> Result<AppDirectories, AppError> {
    let data = setup_app_directories(app_handle)?;
    app_handle.manage(Arc::new(super::acquire_instance_lock(&data)?));
    crate::infrastructure::crash::set_crashes_directory(data.clone());
    let models = setup_model_directory(app_handle)?;
    Ok(AppDirectories { data, models })
}

/// Open and migrate the library, and build the container on it. The container
/// builds without any AI model installed; what needs one says so when used.
async fn open_container(
    app_handle: &AppHandle,
    data_dir: PathBuf,
    background: &Arc<BackgroundTasks>,
) -> Result<Container, AppError> {
    let connection = setup_database(super::former_names::settle(&data_dir).await?).await?;
    let container = Container::new(
        connection.database().clone(),
        Some(app_handle.clone()),
        data_dir,
        Arc::clone(background),
    )
    .await
    .map_err(|error| error.with_context("Failed to create container"))?;
    tracing::info!("DI container initialized");
    Ok(container)
}

/// Delete the unencrypted working copies a crash left behind, then start the
/// scheduler, which makes new ones.
async fn start_backups(container: &Container, cancel: &CancellationToken) {
    match sweep_backup_scratch(container.core.data_dir()).await {
        Ok(0) => {}
        Ok(removed) => {
            tracing::info!(
                removed,
                "Cleaned up stale backup scratch directories on startup"
            );
        }
        Err(error) => {
            tracing::warn!(%error, "Failed to sweep stale backup scratch directories on startup");
        }
    }

    if cancel.is_cancelled() {
        return;
    }

    let scheduler = container.system.startup_auto_backup_use_case();
    if let Err(error) = scheduler.execute().await {
        tracing::warn!(%error, "Failed to start auto-backup scheduler");
    }
}

/// Register the jobs that exchange documents and memories with a Hub.
async fn register_hub_uplink(
    app_handle: &AppHandle,
    container: &Container,
    background: &BackgroundTasks,
) {
    let instance_id = match super::load_or_create_instance_id(container.core.data_dir()) {
        Ok(instance_id) => instance_id,
        Err(error) => {
            tracing::warn!(%error, "Could not load instance id; hub.uplink job handler not registered");
            return;
        }
    };
    let indexer = app_handle
        .try_state::<HubHostController>()
        .map(|controller| app_indexer(container, &controller));
    super::register_hub_uplink_job(container, instance_id, background.token(), indexer).await;
}

fn start_idle_maintenance(container: &Container, background: &BackgroundTasks) {
    let engines = container.engines();
    let context = IdleMaintenanceContext {
        database: container.database().clone(),
        data_dir: container.core.data_dir().to_path_buf(),
        jobs: Arc::clone(container.jobs()),
        runtime_index: container.search.runtime_index(),
        embedding_switch: Arc::clone(&engines.embedding_switch),
        saved_embedding: Arc::new(ActiveModelSpace {
            active_models: container.active_models(),
            starter: Arc::clone(&engines.embedding_starter),
        }),
    };
    spawn_idle_maintenance(context, background);
}

/// Read the stored `summary_index_enabled` search setting, defaulting to off
/// when settings cannot be read so startup never depends on it.
async fn read_summary_tier_flag(settings_repo: &dyn SettingsRepositoryPort) -> bool {
    match settings_repo.get_all().await {
        Ok(settings) => settings.search.summary_index_enabled,
        Err(e) => {
            tracing::warn!(error = %e, "Could not read search settings; summary tier stays off");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[tokio::test]
    async fn deferred_startup_guard_skips_work_when_shutdown_cancelled() {
        let cancel = CancellationToken::new();
        cancel.cancel();

        let ran = AtomicBool::new(false);
        let executed = run_if_active(&cancel, async {
            ran.store(true, Ordering::SeqCst);
        })
        .await;

        assert!(!executed);
        assert!(!ran.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn deferred_startup_guard_executes_when_active() {
        let cancel = CancellationToken::new();
        let ran = AtomicBool::new(false);

        let executed = run_if_active(&cancel, async {
            ran.store(true, Ordering::SeqCst);
        })
        .await;

        assert!(executed);
        assert!(ran.load(Ordering::SeqCst));
    }
}
