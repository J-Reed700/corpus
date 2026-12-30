//! Model directories on disk that no model record owns.

use crate::features::download::download_repository::DownloadRepository;
use crate::infrastructure::persistence::repositories::downloaded_models::DownloadedModelRepository;
use sourcework_core::domain::download::DownloadError;
use sourcework_core::shared::fs::SweepGate;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use tracing::{info, warn};

/// Abandoned `models/**/*.part` files older than 24 hours that no download
/// session can still continue are safe to reclaim.
pub const STALE_MODEL_PART_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

/// Count, on app startup, the model directories no model record names, and
/// keep them.
///
/// That no row names a directory is no evidence it is garbage: the reranker
/// lives here with no row of its own, and a restored
/// backup or a migration can lose rows of models still on disk. Nothing this
/// app records names a directory here as let go of (a deleted model's own
/// delete removes its directory), so none is removed; freeing that space is a
/// user's decision. Returns how many were removed, which is none. Does nothing
/// while `gate` is shut.
pub async fn reconcile_orphaned_files(
    model_repo: Arc<DownloadedModelRepository>,
    models_dir: &Path,
    gate: &SweepGate,
) -> Result<usize, DownloadError> {
    if !gate.is_open() {
        info!("Left the model directories alone: this database does not own the library files");
        return Ok(0);
    }
    if !models_dir.exists() {
        return Ok(0);
    }

    let read_dir = std::fs::read_dir(models_dir)
        .map_err(|e| DownloadError::IoError(format!("Failed to read models directory: {}", e)))?;

    let mut unexplained = 0usize;
    for entry in read_dir {
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                warn!("Failed to read directory entry: {}", e);
                continue;
            }
        };
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(model_id) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        // A row that cannot be read is still a row.
        if let Ok(None) = model_repo.find_by_model_id(model_id).await {
            unexplained += 1;
        }
    }
    if unexplained > 0 {
        info!(
            unexplained,
            "{} model folders no record explains; kept", unexplained
        );
    }
    Ok(0)
}

/// Reclaim stale `*.part` transfer files inside `models_dir` that are older
/// than `max_age` and not referenced by any download session that can still
/// continue, a failed one included: it resumes from its `.part`.
///
/// Finished model weights and directories are never touched. Fail-closed: does
/// nothing if `gate` is shut or if the download repository cannot be read.
pub async fn sweep_stale_model_part_files(
    download_repo: Arc<dyn DownloadRepository>,
    models_dir: &Path,
    gate: &SweepGate,
    max_age: Duration,
) -> Result<usize, DownloadError> {
    if !gate.is_open() {
        return Ok(0);
    }
    if !models_dir.exists() {
        return Ok(0);
    }

    let sessions = download_repo.list().await?;
    let mut protected: HashSet<PathBuf> = HashSet::new();
    for session in sessions {
        let state = session.state();
        if !state.is_terminal() || state.can_resume() {
            let working = session.working_path();
            if let Ok(canon) = std::fs::canonicalize(&working) {
                protected.insert(canon);
            }
            protected.insert(working);
        }
    }

    let models_dir = models_dir.to_path_buf();
    let now = SystemTime::now();
    sourcework_core::shared::runtime::try_blocking("sweep stale model part files", move || {
        let mut removed = 0usize;
        let mut stack: Vec<(PathBuf, usize)> = vec![(models_dir, 0)];
        while let Some((dir, depth)) = stack.pop() {
            // Bounded traversal depth prevents pathological directory trees
            // (models live at depth 1-3 under `models/<id>/...`).
            if depth > 6 {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(file_type) = entry.file_type() else {
                    continue;
                };
                if file_type.is_symlink() {
                    continue;
                }
                if file_type.is_dir() {
                    stack.push((path, depth + 1));
                    continue;
                }
                if !file_type.is_file() {
                    continue;
                }
                let is_part = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|name| name.ends_with(".part"));
                if !is_part {
                    continue;
                }
                let is_protected = protected.contains(&path)
                    || std::fs::canonicalize(&path)
                        .ok()
                        .is_some_and(|canon| protected.contains(&canon));
                if is_protected {
                    continue;
                }
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                let Ok(modified) = meta.modified() else {
                    continue;
                };
                let age = now.duration_since(modified).unwrap_or(Duration::ZERO);
                if age < max_age {
                    continue;
                }
                match std::fs::remove_file(&path) {
                    Ok(()) => {
                        removed += 1;
                    }
                    Err(error) => {
                        warn!(path = %path.display(), %error, "Failed to remove stale model .part file");
                    }
                }
            }
        }
        Ok(removed)
    })
    .await
    .map_err(|e| DownloadError::IoError(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sourcework_core::shared::persistence::Database;

    fn open_gate() -> SweepGate {
        let gate = SweepGate::default();
        gate.open();
        gate
    }

    #[tokio::test]
    async fn orphan_cleanup_keeps_every_directory_no_record_names() {
        let pool = sourcework_core::shared::testing::sqlite::migrated_in_memory()
            .await
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        for id in ["pending", "installed", "orphan"] {
            std::fs::create_dir(dir.path().join(id)).unwrap();
            std::fs::write(dir.path().join(id).join("weights"), b"model data").unwrap();
        }
        // This is the real pending-download shape that the model mapper cannot
        // read: it has a row but no final storage path yet.
        sqlx::query("INSERT INTO models (id, model_id, model_name, base_path, total_size_bytes, status, model_type, architecture, storage_kind, storage_path) VALUES ('pending', 'pending', 'Pending', '', 10, 'downloading', 'chat', 'llama', 'local_file', NULL)")
            .execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO models (id, model_id, model_name, base_path, total_size_bytes, status, model_type, architecture, storage_kind, storage_path) VALUES ('installed', 'installed', 'Installed', '', 10, 'completed', 'chat', 'llama', 'local_dir', ?)")
            .bind(dir.path().join("installed").to_str().unwrap())
            .execute(&pool).await.unwrap();
        let repo = Arc::new(DownloadedModelRepository::new(Database::new(pool.clone())));
        assert!(repo.find_by_model_id("pending").await.is_err());
        assert!(repo.find_by_model_id("installed").await.unwrap().is_some());

        assert_eq!(
            reconcile_orphaned_files(repo, dir.path(), &open_gate())
                .await
                .unwrap(),
            0
        );
        for id in ["pending", "installed", "orphan"] {
            assert_eq!(
                std::fs::read(dir.path().join(id).join("weights")).unwrap(),
                b"model data"
            );
        }
    }

    #[tokio::test]
    async fn orphan_cleanup_never_deletes_models_when_the_database_is_unavailable() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect(":memory:")
            .await
            .unwrap();
        pool.close().await;
        let dir = tempfile::tempdir().unwrap();
        let model = dir.path().join("model");
        std::fs::create_dir(&model).unwrap();
        std::fs::write(model.join("weights"), b"keep").unwrap();
        let repo = Arc::new(DownloadedModelRepository::new(Database::new(pool.clone())));

        assert_eq!(
            reconcile_orphaned_files(repo, dir.path(), &open_gate())
                .await
                .unwrap(),
            0
        );
        assert_eq!(std::fs::read(model.join("weights")).unwrap(), b"keep");
    }

    #[tokio::test]
    async fn orphan_cleanup_keeps_every_model_while_the_gate_is_shut() {
        let pool = sourcework_core::shared::testing::sqlite::migrated_in_memory()
            .await
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let orphan = dir.path().join("orphan");
        std::fs::create_dir(&orphan).unwrap();
        std::fs::write(orphan.join("weights"), b"keep").unwrap();
        let repo = Arc::new(DownloadedModelRepository::new(Database::new(pool.clone())));

        let removed = reconcile_orphaned_files(repo, dir.path(), &SweepGate::default())
            .await
            .unwrap();

        assert_eq!(removed, 0);
        assert_eq!(std::fs::read(orphan.join("weights")).unwrap(), b"keep");
    }

    #[tokio::test]
    async fn stale_model_part_sweep_removes_only_unreferenced_aged_part_files() {
        use crate::features::download::download_repository::mock::MockDownloadRepository;
        use sourcework_core::domain::download::{part_path, DownloadSession};

        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("qwen-3b");
        std::fs::create_dir_all(&nested).unwrap();

        let paused_dest = nested.join("paused.gguf");
        let paused_part = part_path(&paused_dest);
        let orphan_part = nested.join("abandoned.gguf.part");
        let weights = nested.join("finished.gguf");
        std::fs::write(&paused_part, b"resumable").unwrap();
        let failed_dest = nested.join("failed.gguf");
        let failed_part = part_path(&failed_dest);
        std::fs::write(&failed_part, b"resumable after a failure").unwrap();
        std::fs::write(&orphan_part, b"stale partial").unwrap();
        std::fs::write(&weights, b"final weights").unwrap();

        let repo = Arc::new(MockDownloadRepository::new());
        let mut paused = DownloadSession::new(
            "paused-1".into(),
            "https://example.com/paused.gguf".into(),
            paused_dest,
            Some(100),
            None,
        )
        .unwrap();
        paused.pause().unwrap();
        repo.create(&paused).await.unwrap();
        let mut failed = DownloadSession::new(
            "failed-1".into(),
            "https://example.com/failed.gguf".into(),
            failed_dest,
            Some(100),
            None,
        )
        .unwrap();
        failed.fail("connection lost".into()).unwrap();
        repo.create(&failed).await.unwrap();

        // Shut gate deletes nothing.
        assert_eq!(
            sweep_stale_model_part_files(
                repo.clone(),
                dir.path(),
                &SweepGate::default(),
                Duration::ZERO,
            )
            .await
            .unwrap(),
            0
        );
        assert!(orphan_part.exists());

        // High max_age spares fresh orphan .part files.
        assert_eq!(
            sweep_stale_model_part_files(
                repo.clone(),
                dir.path(),
                &open_gate(),
                Duration::from_secs(3600),
            )
            .await
            .unwrap(),
            0
        );
        assert!(orphan_part.exists());

        // Zero max_age sweeps the unreferenced .part while keeping the parts a
        // session can continue from and the final weights.
        let removed = sweep_stale_model_part_files(repo, dir.path(), &open_gate(), Duration::ZERO)
            .await
            .unwrap();
        assert_eq!(removed, 1);
        assert!(!orphan_part.exists());
        assert!(paused_part.exists());
        assert!(failed_part.exists());
        assert!(weights.exists());
    }
}
