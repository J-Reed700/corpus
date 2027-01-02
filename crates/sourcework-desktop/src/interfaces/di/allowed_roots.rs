//! The directories file-read IPC is allowed to reach, recomputed from settings.

use crate::infrastructure::security::FileAccessConfig;
use sourcework_core::application::ports::SettingsRepositoryPort;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

/// Recomputes `FileAccessConfig`'s allowed roots. One instance is shared by
/// the Container (startup) and the settings side effects (every write).
pub(crate) struct AllowedRoots {
    settings_repo: Arc<dyn SettingsRepositoryPort>,
    data_dir: PathBuf,
    app_owned_roots: Vec<PathBuf>,
    file_access_config: Arc<FileAccessConfig>,
    /// Arrives in `Container::with_app_handle`, after construction.
    app_handle: OnceLock<tauri::AppHandle>,
}

impl AllowedRoots {
    pub(crate) fn new(
        settings_repo: Arc<dyn SettingsRepositoryPort>,
        data_dir: PathBuf,
        app_owned_roots: Vec<PathBuf>,
        file_access_config: Arc<FileAccessConfig>,
    ) -> Self {
        Self {
            settings_repo,
            data_dir,
            app_owned_roots,
            file_access_config,
            app_handle: OnceLock::new(),
        }
    }

    pub(crate) fn set_app_handle(&self, handle: tauri::AppHandle) {
        let _ = self.app_handle.set(handle);
    }

    /// Recompute which directories file-read IPC is allowed to reach.
    ///
    /// The policy is: the app's own folders (its data, the imported-file
    /// library and the web archive), plus the user's vault and every folder
    /// they have asked us to index.
    /// Anything else in `$HOME` — SSH keys, cloud credentials, browser profiles — stays
    /// unreadable over IPC.
    ///
    /// Must run at startup once settings are readable, and again after any
    /// change to the vault path or the indexed-folder list; otherwise a
    /// newly added folder is unreadable, or a removed one stays readable.
    pub(crate) async fn refresh(&self) -> sourcework_core::shared::error::Result<()> {
        let settings = self.settings_repo.get_all().await?;

        let mut roots = self.app_owned_roots.clone();
        let mut user_roots: Vec<PathBuf> = Vec::new();

        if settings.vault.enabled {
            // An empty path is the default folder, not no folder.
            user_roots.extend(sourcework_core::shared::fs::roots::resolve_vault_root(
                &settings.vault.vault_path,
            ));
        }

        for indexed in &settings.indexing.indexed_paths {
            if !indexed.is_empty() {
                user_roots.push(PathBuf::from(indexed));
            }
        }

        for candidate in user_roots {
            if let Err(err) = sourcework_core::shared::fs::confinement::reject_sensitive_root(
                &candidate,
                Some(&self.data_dir),
            ) {
                tracing::warn!(
                    path = %candidate.display(),
                    error = %err,
                    "skipping sensitive directory from file-access allowed roots"
                );
                continue;
            }
            roots.push(candidate);
        }

        // The viewers load images and audio over `asset://`, whose static
        // scope is only the app data and the library; the user's own folders
        // are opened to it here, as to IPC. Tauri cannot take a directory back
        // out of the scope, so a removed folder stays viewable until restart.
        if let Some(handle) = self.app_handle.get() {
            use tauri::Manager;
            let scope = handle.asset_protocol_scope();
            for root in &roots {
                if let Err(err) = scope.allow_directory(root, true) {
                    tracing::warn!(
                        path = %root.display(),
                        error = %err,
                        "could not open directory to the asset protocol; continuing with remaining roots"
                    );
                    continue;
                }
            }
        }

        let count = roots.len();
        let file_access_config = Arc::clone(&self.file_access_config);
        sourcework_core::shared::runtime::try_blocking("canonicalize allowed roots", move || {
            file_access_config.set_allowed_roots(roots)
        })
        .await?;
        tracing::info!(count, "recomputed file-access allowed roots");
        Ok(())
    }
}
