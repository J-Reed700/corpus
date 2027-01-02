//! Replacement backups must describe exactly the database state being removed.
use super::{
    export,
    files::{atomic_write, managed_path},
    guards, hash, invalid, json_string,
    local_links::{outline, Outline},
    now,
    records::BackupExportRecord,
};
use crate::{
    dto::LearningProgramDto,
    pack::{encode_learning_pack_with_manifest, LearningPackInput},
    portability_dto::{ExportLearningPackRequestDto, LearningPackExportOptionsDto},
};
use sha2::{Digest, Sha256};
use sourcework_core::shared::error::{AppError, Result};
use sourcework_runtime::persistence::{Database, WriteTx};
use sqlx::SqliteConnection;
use std::{collections::HashSet, path::Path};

#[cfg(test)]
#[path = "replacement_tests.rs"]
mod tests;

/// Maximum optimistic-concurrency retries when another writer modifies the
/// replaced course during off-lock backup compression. This bounds retry loops
/// under sustained contention, not user data.
const MAX_BACKUP_OCC_ATTEMPTS: usize = 3;

/// A recovery backup carries everything a pack can.
const BACKUP_OPTIONS: LearningPackExportOptionsDto = LearningPackExportOptionsDto {
    include_evidence: true,
    include_practical_artifacts: true,
    include_source_bodies: true,
    source_body_redistribution_confirmed: true,
};

async fn require_pending_preview(
    connection: &mut SqliteConnection,
    preview_id: &str,
) -> Result<()> {
    let pending = sqlx::query_scalar::<_, String>(
        "SELECT status FROM learning_pack_import_previews WHERE id=? AND status='pending'",
    )
    .bind(preview_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    if pending.is_none() {
        return Err(invalid("Pack preview changed while it was being applied."));
    }
    Ok(())
}

/// Readies a `WriteTx` to apply the preview: the preview is still pending, no
/// job is preparing the course it replaces, and any replacement backup has been
/// snapshotted, compressed, and written to disk outside the global `WriteTx`
/// and then verified, under `WriteTx`, to hold what the course holds now.
pub(super) async fn prepare_apply(
    database: &Database,
    managed_dir: &Path,
    preview_id: &str,
    program_id: &str,
    replaces_program: bool,
) -> Result<(WriteTx, Option<BackupExportRecord>)> {
    for _attempt in 0..MAX_BACKUP_OCC_ATTEMPTS {
        let (backed_up, backup) = if replaces_program {
            capture_backup_outside_write_tx(database, managed_dir, preview_id, program_id).await?
        } else {
            (None, None)
        };

        let mut tx = database.begin_write().await?;
        sqlx::query("PRAGMA defer_foreign_keys=ON")
            .execute(&mut *tx)
            .await
            .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
        if let Err(err) = require_pending_preview(&mut tx, preview_id).await {
            let _ = tx.rollback().await;
            cleanup_stale_backup(backup.as_ref()).await;
            return Err(err);
        }
        if !replaces_program {
            return Ok((tx, None));
        }
        // A job may have started after the preview; deleting the course now would
        // remove its rows from under the worker.
        if guards::active_job_exists(&mut tx, program_id).await? {
            let _ = tx.rollback().await;
            cleanup_stale_backup(backup.as_ref()).await;
            return Err(invalid(guards::PREPARING));
        }
        let exists_now = sqlx::query_scalar::<_, i64>("SELECT 1 FROM learning_programs WHERE id=?")
            .bind(program_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(sourcework_runtime::persistence::PersistenceError::from)?
            .is_some();
        if exists_now {
            if let Err(err) = require_recoverable_on(&mut tx, program_id).await {
                let _ = tx.rollback().await;
                cleanup_stale_backup(backup.as_ref()).await;
                return Err(err);
            }
        }
        let current = if exists_now {
            match export::snapshot_on(&mut tx, program_id, &BACKUP_OPTIONS)
                .await
                .and_then(|snapshot| content_digest(&snapshot))
            {
                Ok(digest) => Some(digest),
                Err(err) => {
                    let _ = tx.rollback().await;
                    cleanup_stale_backup(backup.as_ref()).await;
                    return Err(err);
                }
            }
        } else {
            None
        };
        if current == backed_up {
            return Ok((tx, backup));
        }
        // A concurrent writer modified the course while we compressed/wrote
        // the backup outside WriteTx; release WriteTx, discard the stale file,
        // and re-snapshot the newer committed state.
        tx.rollback().await?;
        cleanup_stale_backup(backup.as_ref()).await;
    }

    Err(invalid(
        "The course changed while preparing its replacement backup. Try applying the import again.",
    ))
}

/// Deletes the replaced program and its associated study deck inside the
/// replacing write transaction.
pub(super) async fn delete_replaced_program(tx: &mut WriteTx, program_id: &str) -> Result<()> {
    sqlx::query("DELETE FROM study_decks WHERE id=(SELECT deck_id FROM learning_memory WHERE program_id=? AND deck_id IS NOT NULL)")
        .bind(program_id)
        .execute(&mut **tx)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    sqlx::query("DELETE FROM learning_programs WHERE id=?")
        .bind(program_id)
        .execute(&mut **tx)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    Ok(())
}

async fn cleanup_stale_backup(backup: Option<&BackupExportRecord>) {
    if let Some(record) = backup {
        if let Err(error) = tokio::fs::remove_file(&record.destination_path).await {
            if error.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!(
                    %error,
                    path = %record.destination_path,
                    "could not remove stale replacement backup after concurrent course update"
                );
            }
        }
    }
}

pub(super) async fn require_recoverable_on(
    connection: &mut SqliteConnection,
    program_id: &str,
) -> Result<()> {
    match unrecoverable_reason(connection, program_id).await? {
        Some(reason) => Err(invalid(reason)),
        None => Ok(()),
    }
}

/// Why replacing this course would lose data no pack can restore, in words
/// the preview shows as they are.
pub(super) async fn unrecoverable_reason(
    connection: &mut SqliteConnection,
    program_id: &str,
) -> Result<Option<String>> {
    // A replace refuses only for the learner's own work that it cannot put
    // back. Hidden evaluator files, exercise sessions (which take their
    // events, examples and debriefs with them) and scorecards are in no pack.
    // What the app makes again (practice and drill decisions) is let go, and
    // `local_links` puts the rest back. Check under the
    // replacement lock as well as during preview.
    const OMITTED: &[(&str, &str)] = &[
        ("hidden practical evaluators", "SELECT COUNT(*) FROM learning_practical_files f JOIN learning_practical_activities a ON a.id=f.activity_id WHERE a.program_id=? AND f.role IN ('check','solution')"),
        ("exercise sessions", "SELECT COUNT(*) FROM learning_exercise_sessions WHERE program_id=?"),
        ("exercise scorecards", "SELECT COUNT(*) FROM learning_scorecards c JOIN learning_simulation_sessions s ON s.id=c.session_id WHERE s.program_id=?"),
    ];
    for &(label, sql) in OMITTED {
        if sqlx::query_scalar::<_, i64>(sql)
            .bind(program_id)
            .fetch_one(&mut *connection)
            .await
            .map_err(sourcework_runtime::persistence::PersistenceError::from)?
            > 0
        {
            return Ok(Some(format!("Replace was blocked because the target has {label} that this pack version cannot restore. The existing program was left unchanged.")));
        }
    }
    Ok(None)
}

/// What a replace discards that the learner should hear about first: a review
/// that is not finished keeps its draft in its job's checkpoints, the course
/// plan only fits the outline it was made for, and a lab draft only returns to
/// the revision of the exercise it was written for. Said, not refused, so a
/// course with a failed lesson can still come back.
pub(super) async fn replace_warnings(
    connection: &mut SqliteConnection,
    incoming: &LearningProgramDto,
    incoming_exercises: &HashSet<(String, i64)>,
    carries_evidence: bool,
) -> Result<Vec<String>> {
    let program_id = &incoming.summary.id;
    let mut warnings = Vec::new();
    if !carries_evidence && has_learner_evidence(connection, program_id).await? {
        warnings.push("Replacing discards your quiz results, flashcards and their review history, practice work and Canvas pages for this course, because this file was exported without learner evidence. They stay only in the backup that is saved first.".into());
    }
    let exercises: Vec<(String, i64)> =
        sqlx::query_as("SELECT id,revision FROM learning_practical_activities WHERE program_id=?")
            .bind(program_id)
            .fetch_all(&mut *connection)
            .await
            .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    match exercises
        .iter()
        .filter(|(id, _)| !incoming_exercises.iter().any(|(incoming, _)| incoming == id))
        .count()
    {
        0 => {}
        1 => warnings.push("Replacing discards 1 practical exercise and your work on it, because this file does not carry it. It stays only in the backup that is saved first.".into()),
        count => warnings.push(format!("Replacing discards {count} practical exercises and your work on them, because this file does not carry them. They stay only in the backup that is saved first.")),
    }
    let unfinished: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM learning_lesson_reviews WHERE program_id=? AND state<>'ready'",
    )
    .bind(program_id)
    .fetch_one(&mut *connection)
    .await
    .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    match unfinished {
        0 => {}
        1 => warnings.push("Replacing discards 1 unfinished lesson review on this computer; that lesson will need preparing again.".into()),
        count => warnings.push(format!("Replacing discards {count} unfinished lesson reviews on this computer; those lessons will need preparing again.")),
    }
    let planned: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM learning_course_plan_lessons e JOIN learning_programs p ON p.id=e.program_id AND p.content_revision=e.outline_revision WHERE e.program_id=?)",
    )
    .bind(program_id)
    .fetch_one(&mut *connection)
    .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    let incoming_outline: Outline = incoming
        .modules
        .iter()
        .flat_map(|module| &module.lessons)
        .map(|lesson| {
            (
                lesson.id.clone(),
                lesson.title.clone(),
                lesson.objective.clone(),
            )
        })
        .collect();
    if planned && outline(connection, program_id).await? != incoming_outline {
        warnings.push("Replacing discards the course plan and any changes made to it, because this pack has a different outline; it will be rebuilt when lessons are next prepared.".into());
    }
    let drafts: Vec<(String, i64)> = sqlx::query_as(
        "SELECT d.activity_id,d.activity_revision FROM learning_practical_drafts d JOIN learning_practical_activities a ON a.program_id=d.program_id AND a.id=d.activity_id AND a.revision=d.activity_revision WHERE d.program_id=?",
    )
    .bind(program_id)
    .fetch_all(&mut *connection)
    .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    match drafts
        .iter()
        .filter(|draft| !incoming_exercises.contains(*draft))
        .count()
    {
        0 => {}
        1 => warnings.push("1 unsaved lab draft cannot be put back, because this pack does not carry the exercise it was written for.".into()),
        count => warnings.push(format!("{count} unsaved lab drafts cannot be put back, because this pack does not carry the exercises they were written for.")),
    }
    Ok(warnings)
}

/// Whether this course has anything of the learner's that only a file exported
/// with learner evidence can put back.
async fn has_learner_evidence(connection: &mut SqliteConnection, program_id: &str) -> Result<bool> {
    const WORK: &[&str] = &[
        "SELECT EXISTS(SELECT 1 FROM learning_assessment_forms WHERE program_id=?)",
        "SELECT EXISTS(SELECT 1 FROM learning_diagnostic_attempts WHERE program_id=?)",
        "SELECT EXISTS(SELECT 1 FROM learning_practice_sessions WHERE program_id=?)",
        "SELECT EXISTS(SELECT 1 FROM learning_evidence_events WHERE program_id=?)",
        "SELECT EXISTS(SELECT 1 FROM learning_canvases WHERE program_id=?)",
        "SELECT EXISTS(SELECT 1 FROM study_cards c JOIN learning_memory m ON m.deck_id=c.deck_id WHERE m.program_id=?)",
    ];
    for &sql in WORK {
        if sqlx::query_scalar::<_, bool>(sql)
            .bind(program_id)
            .fetch_one(&mut *connection)
            .await
            .map_err(sourcework_runtime::persistence::PersistenceError::from)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// SHA-256 of what a backup holds. The pack ID and creation time differ on
/// every export of the same rows, so they are left out.
fn content_digest(snapshot: &LearningPackInput) -> Result<[u8; 32]> {
    let unserializable = |error: serde_json::Error| AppError::Serialization(error.to_string());
    let mut hasher = Sha256::new();
    serde_json::to_writer(
        &mut hasher,
        &(
            snapshot.schema_version,
            &snapshot.title,
            &snapshot.application_version,
            &snapshot.privacy,
        ),
    )
    .map_err(unserializable)?;
    for entry in &snapshot.entries {
        // The path and length frame the bytes, so entries cannot run together.
        serde_json::to_writer(&mut hasher, &(&entry.path, &entry.kind, entry.bytes.len()))
            .map_err(unserializable)?;
        hasher.update(&entry.bytes);
    }
    Ok(hasher.finalize().into())
}

/// Captures a point-in-time read snapshot of the replaced course and compresses
/// plus fsyncs its durable backup outside any `WriteTx`, returning both the
/// digest of that snapshot and the written backup record.
async fn capture_backup_outside_write_tx(
    database: &Database,
    managed_dir: &Path,
    preview_id: &str,
    program_id: &str,
) -> Result<(Option<[u8; 32]>, Option<BackupExportRecord>)> {
    let mut read = database.begin_read().await?;
    require_pending_preview(&mut read, preview_id).await?;
    if guards::active_job_exists(&mut read, program_id).await? {
        return Err(invalid(guards::PREPARING));
    }
    let exists = sqlx::query_scalar::<_, i64>("SELECT 1 FROM learning_programs WHERE id=?")
        .bind(program_id)
        .fetch_optional(&mut *read)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    if exists.is_none() {
        read.commit().await?;
        return Ok((None, None));
    }
    require_recoverable_on(&mut read, program_id).await?;
    let id = uuid::Uuid::new_v4().to_string();
    let request = ExportLearningPackRequestDto {
        operation_id: uuid::Uuid::new_v4().to_string(),
        program_id: program_id.into(),
        options: BACKUP_OPTIONS,
    };
    let snapshot = export::snapshot_on(&mut read, program_id, &request.options).await?;
    read.commit().await?;

    let (digest, (bytes, manifest)) = tokio::task::spawn_blocking(move || {
        let digest = content_digest(&snapshot)?;
        encode_learning_pack_with_manifest(snapshot).map(|encoded| (digest, encoded))
    })
    .await
    .map_err(|error| {
        AppError::InternalError(format!(
            "Learning pack backup compression task failed: {error}"
        ))
    })??;
    let path = managed_path(managed_dir, &format!("backup-{id}")).await?;
    atomic_write(&path, &bytes).await?;
    Ok((
        Some(digest),
        Some(BackupExportRecord {
            id,
            program_id: program_id.into(),
            payload_hash: hash(&request)?,
            operation_id: request.operation_id,
            format_version: i64::from(manifest.version),
            root_sha256: manifest.root_sha256.clone(),
            destination_path: path.to_string_lossy().into_owned(),
            privacy_manifest_json: json_string(&manifest.privacy)?,
            entry_manifest_json: json_string(&manifest.entries)?,
            manifest_json: json_string(&manifest)?,
            created_at: now(),
        }),
    ))
}
