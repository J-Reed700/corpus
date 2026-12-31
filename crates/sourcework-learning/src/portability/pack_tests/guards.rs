//! Cancel and apply accept only pending previews, replay by operation and
//! refuse a pack whose bytes changed after it was previewed.
use super::id;
use crate::{
    pack_repository::LearningPackRepository,
    portability_dto::{
        ApplyLearningPackImportRequestDto, CancelLearningPackImportPreviewRequestDto,
        ExportLearningPackRequestDto, LearningPackConflictPolicy, LearningPackExportOptionsDto,
        LearningPackImportPreviewDto, LearningPackPreviewStatus,
        PreviewLearningPackImportRequestDto,
    },
    repository::LearningRepository,
    tests::{fixture, pool},
};
use sourcework_core::shared::error::{AppError, Result};
use sourcework_runtime::persistence::Database;
use sqlx::SqlitePool;

#[track_caller]
fn assert_invalid<T: std::fmt::Debug>(result: Result<T>) {
    assert!(
        matches!(result, Err(AppError::InvalidInput(_))),
        "expected InvalidInput, got {result:?}"
    );
}

#[track_caller]
fn assert_not_found<T: std::fmt::Debug>(result: Result<T>) {
    assert!(
        matches!(result, Err(AppError::NotFound(_))),
        "expected NotFound, got {result:?}"
    );
}

async fn programs(pool: &SqlitePool) -> Result<i64> {
    Ok(sqlx::query_scalar("SELECT COUNT(*) FROM learning_programs")
        .fetch_one(pool)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?)
}

/// Creates a program, exports it and returns the pack path.
async fn exported_pack(db: &Database, packs: &LearningPackRepository) -> Result<String> {
    let program = fixture();
    LearningRepository::new(db.clone()).create(&program).await?;
    let exported = packs
        .export(&ExportLearningPackRequestDto {
            operation_id: id(),
            program_id: program.summary.id.clone(),
            options: LearningPackExportOptionsDto {
                include_evidence: false,
                include_practical_artifacts: false,
                include_source_bodies: false,
                source_body_redistribution_confirmed: false,
            },
        })
        .await?;
    Ok(exported.exports[0].destination_path.clone())
}

async fn preview(
    packs: &LearningPackRepository,
    path: &str,
) -> Result<LearningPackImportPreviewDto> {
    let preview_id = id();
    let workspace = packs
        .preview(&PreviewLearningPackImportRequestDto {
            operation_id: id(),
            preview_id: preview_id.clone(),
            source_path: path.into(),
            conflict_policy: LearningPackConflictPolicy::CreateCopy,
        })
        .await?;
    workspace
        .import_previews
        .into_iter()
        .find(|p| p.id == preview_id)
        .ok_or_else(|| AppError::NotFound("preview row".into()))
}

fn apply_request(preview: &LearningPackImportPreviewDto) -> ApplyLearningPackImportRequestDto {
    ApplyLearningPackImportRequestDto {
        operation_id: id(),
        preview_id: preview.id.clone(),
        expected_root_sha256: preview.manifest.root_sha256.clone(),
    }
}

#[tokio::test]
async fn only_a_pending_preview_can_be_cancelled_or_applied() -> Result<()> {
    let pool = pool().await?;
    let db = Database::new(pool.clone());
    let dir = tempfile::tempdir().expect("pack workspace");
    let packs = LearningPackRepository::new(
        db.clone(),
        dir.path().join("learning-packs"),
        dir.path().to_path_buf(),
    );
    let path = exported_pack(&db, &packs).await?;
    let before = programs(&pool).await?;

    let cancelled = preview(&packs, &path).await?;
    assert_eq!(cancelled.status, LearningPackPreviewStatus::Pending);
    let cancel = CancelLearningPackImportPreviewRequestDto {
        operation_id: id(),
        preview_id: cancelled.id.clone(),
    };
    packs.cancel(&cancel).await?;
    let replayed = packs.cancel(&cancel).await?;
    assert_eq!(
        replayed
            .import_previews
            .iter()
            .find(|p| p.id == cancelled.id)
            .map(|p| p.status),
        Some(LearningPackPreviewStatus::Cancelled)
    );
    assert_invalid(
        packs
            .cancel(&CancelLearningPackImportPreviewRequestDto {
                operation_id: id(),
                preview_id: cancelled.id.clone(),
            })
            .await,
    );
    assert_not_found(
        packs
            .cancel(&CancelLearningPackImportPreviewRequestDto {
                operation_id: id(),
                preview_id: id(),
            })
            .await,
    );
    assert_invalid(
        packs
            .cancel(&CancelLearningPackImportPreviewRequestDto {
                operation_id: "not-a-uuid".into(),
                preview_id: cancelled.id.clone(),
            })
            .await,
    );
    assert_invalid(packs.apply(&apply_request(&cancelled)).await);
    let mut unknown = apply_request(&cancelled);
    unknown.preview_id = id();
    assert_not_found(packs.apply(&unknown).await);
    assert_eq!(programs(&pool).await?, before);

    let pending = preview(&packs, &path).await?;
    let mut wrong_root = apply_request(&pending);
    wrong_root.expected_root_sha256 = "0".repeat(64);
    assert_invalid(packs.apply(&wrong_root).await);
    assert_eq!(
        programs(&pool).await?,
        before,
        "a refused apply writes nothing"
    );

    let apply = apply_request(&pending);
    packs.apply(&apply).await?;
    packs.apply(&apply).await?;
    assert_eq!(
        programs(&pool).await?,
        before + 1,
        "a replayed apply imports once"
    );
    let status: String =
        sqlx::query_scalar("SELECT status FROM learning_pack_import_previews WHERE id=?")
            .bind(&pending.id)
            .fetch_one(&pool)
            .await
            .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    assert_eq!(status, "applied");
    assert_invalid(packs.apply(&apply_request(&pending)).await);
    assert_eq!(programs(&pool).await?, before + 1);
    Ok(())
}

#[tokio::test]
async fn a_pack_rewritten_after_preview_is_not_applied() -> Result<()> {
    let pool = pool().await?;
    let db = Database::new(pool.clone());
    let dir = tempfile::tempdir().expect("pack workspace");
    let packs = LearningPackRepository::new(
        db.clone(),
        dir.path().join("learning-packs"),
        dir.path().to_path_buf(),
    );
    let path = exported_pack(&db, &packs).await?;
    let other_path = exported_pack(&db, &packs).await?;
    let previewed = preview(&packs, &path).await?;
    let before = programs(&pool).await?;

    std::fs::copy(&other_path, &path).expect("replace the previewed pack");
    assert_invalid(packs.apply(&apply_request(&previewed)).await);
    assert_eq!(programs(&pool).await?, before);
    let status: String =
        sqlx::query_scalar("SELECT status FROM learning_pack_import_previews WHERE id=?")
            .bind(&previewed.id)
            .fetch_one(&pool)
            .await
            .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    assert_eq!(
        status, "pending",
        "a refused apply leaves the preview pending"
    );
    Ok(())
}

#[tokio::test]
async fn a_previous_versions_pack_imports_without_the_private_content_of_its_snapshots(
) -> Result<()> {
    let pool = pool().await?;
    let db = Database::new(pool.clone());
    let dir = tempfile::tempdir().expect("pack workspace");
    let packs = super::packs(&db, dir.path());
    let program = fixture();
    LearningRepository::new(db.clone()).create(&program).await?;
    let activity_id = id();
    sqlx::query("INSERT INTO learning_practical_activities(id,program_id,lesson_id,kind,title,brief,status,practice_mode,allowed_aids_json,outcome_ids_json,source_version_ids_json,rubric_json,runtime_kind,generator_model,revision,created_at,updated_at) VALUES(?,?,?,'exercise','Two Sum','Solve two sum','ready','practice','[]','[]','[]','[]','none','test-model',1,1,1)")
        .bind(&activity_id)
        .bind(&program.summary.id)
        .bind(&program.modules[0].lessons[0].id)
        .execute(&pool)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    sqlx::query("INSERT INTO learning_practical_runs(id,program_id,activity_id,activity_revision,activity_snapshot_json,operation_id,payload_hash,status,learner_files_json,created_at,completed_at) VALUES(?,?,?,1,'{}',?,'hash','passed','[]',2,3)")
        .bind(id())
        .bind(&program.summary.id)
        .bind(&activity_id)
        .bind(id())
        .execute(&pool)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    let exported = packs
        .export(&super::move_request(&program.summary.id))
        .await?;
    let path = exported.exports[0].destination_path.clone();

    // The previous exporter left these inside attempt snapshots.
    let snapshot = serde_json::json!({
        "title": "Two Sum",
        "workspaceOwnerToken": "owner-token-from-elsewhere",
        "files": [
            {"path": "solution.py", "role": "starter", "content": "def solve(): pass"},
            {"path": "checks.py", "role": "check", "content": "HIDDEN_CHECK_SUITE"}
        ]
    })
    .to_string();
    let decoded = crate::pack::decode_learning_pack(&std::fs::read(&path).expect("read pack"))?;
    let older = super::repack(&decoded, |input| {
        let entry = input
            .entries
            .iter_mut()
            .find(|entry| entry.path == crate::pack::sections::PRACTICAL_ENTRY)
            .expect("practical entry");
        let mut practical: serde_json::Value =
            serde_json::from_slice(&entry.bytes).expect("practical entry parses");
        practical["runSnapshots"][0]["activitySnapshot"] = snapshot.clone().into();
        entry.bytes = serde_json::to_vec(&practical).expect("practical entry encodes");
    })?;
    std::fs::write(&path, older).expect("write older pack");

    let previewed = preview(&packs, &path).await?;
    assert!(previewed.can_apply);
    packs.apply(&apply_request(&previewed)).await?;

    let runs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM learning_practical_runs WHERE instr(activity_snapshot_json,'def solve')>0",
    )
    .fetch_one(&pool)
    .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    assert_eq!(runs, 1, "the imported run keeps its public files");
    let leaked: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM learning_practical_runs WHERE instr(activity_snapshot_json,'HIDDEN_CHECK_SUITE')>0 OR instr(activity_snapshot_json,'owner-token-from-elsewhere')>0",
    )
    .fetch_one(&pool)
    .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    assert_eq!(leaked, 0);
    Ok(())
}
