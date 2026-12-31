use super::*;
use crate::{
    dto::LearningProgramDto,
    pack::decode_learning_pack,
    pack_repository::LearningPackRepository,
    portability_dto::{LearningPackConflictPolicy, PreviewLearningPackImportRequestDto},
    repository::LearningRepository,
    tests::fixture,
};
use sourcework_runtime::persistence::Database;
use sqlx::SqlitePool;
use std::time::Duration;

async fn setup() -> Result<(
    tempfile::TempDir,
    SqlitePool,
    Database,
    LearningProgramDto,
    String,
)> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("replacement.sqlite");
    sourcework_runtime::testing::sqlite::write_migrated(&path).await?;
    let options = crate::test_support::file_options(path);
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(2)
        .connect_with(options)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    let database = Database::new(pool.clone());
    let program = fixture();
    LearningRepository::new(database.clone())
        .create(&program)
        .await?;
    let packs = LearningPackRepository::new(
        database.clone(),
        directory.path().join("learning-packs"),
        directory.path().to_path_buf(),
    );
    let exported = packs
        .export(&ExportLearningPackRequestDto {
            operation_id: uuid::Uuid::new_v4().to_string(),
            program_id: program.summary.id.clone(),
            options: LearningPackExportOptionsDto {
                include_evidence: true,
                include_practical_artifacts: true,
                include_source_bodies: true,
                source_body_redistribution_confirmed: true,
            },
        })
        .await?;
    let preview_id = uuid::Uuid::new_v4().to_string();
    let preview = packs
        .preview(&PreviewLearningPackImportRequestDto {
            operation_id: uuid::Uuid::new_v4().to_string(),
            preview_id: preview_id.clone(),
            source_path: exported.exports[0].destination_path.clone(),
            conflict_policy: LearningPackConflictPolicy::ReplaceAfterBackup,
        })
        .await?;
    assert!(preview.import_previews[0].can_apply);
    Ok((directory, pool, database, program, preview_id))
}

async fn backup_program(backup: &BackupExportRecord) -> Result<LearningProgramDto> {
    let bytes = tokio::fs::read(&backup.destination_path).await?;
    let decoded = decode_learning_pack(&bytes)?;
    Ok(serde_json::from_slice(
        &decoded.entries[crate::pack::sections::PROGRAM_ENTRY],
    )?)
}

#[tokio::test]
async fn replacement_keeps_other_writers_out_until_after_delete_or_rollback() -> Result<()> {
    let (directory, pool, database, program, preview_id) = setup().await?;
    let (mut tx, backup) = prepare_apply(
        &database,
        directory.path(),
        &preview_id,
        &program.summary.id,
        true,
    )
    .await?;
    let saved = backup_program(&backup.expect("durable backup")).await?;
    assert_eq!(saved.summary.title, program.summary.title);

    let write = sqlx::query("UPDATE learning_programs SET title='Later save' WHERE id=?")
        .bind(&program.summary.id)
        .execute(&pool);
    tokio::pin!(write);
    tokio::select! {
        result = &mut write => panic!("A writer slipped between backup and replacement: {result:?}"),
        _ = tokio::time::sleep(Duration::from_millis(100)) => {},
    }
    sqlx::query("DELETE FROM learning_programs WHERE id=?")
        .bind(&program.summary.id)
        .execute(&mut *tx)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    tokio::select! {
        result = &mut write => panic!("A writer escaped the replacement transaction: {result:?}"),
        _ = tokio::time::sleep(Duration::from_millis(100)) => {},
    }
    // A failed restoration leaves the old program intact, then releases writers.
    tx.rollback()
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    assert_eq!(
        write
            .await
            .map_err(sourcework_runtime::persistence::db_err)?
            .rows_affected(),
        1
    );
    assert_eq!(
        LearningRepository::new(database.clone())
            .get(&program.summary.id)
            .await?
            .summary
            .title,
        "Later save"
    );
    pool.close().await;
    Ok(())
}

#[tokio::test]
async fn replacement_captures_prior_writer_even_without_a_program_revision_bump() -> Result<()> {
    let (directory, pool, database, program, preview_id) = setup().await?;
    let mut writer = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    sqlx::query("UPDATE learning_programs SET title='Saved while import was starting' WHERE id=?")
        .bind(&program.summary.id)
        .execute(&mut *writer)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    let begin = async {
        prepare_apply(
            &database,
            directory.path(),
            &preview_id,
            &program.summary.id,
            true,
        )
        .await
    };
    tokio::pin!(begin);
    tokio::select! {
        _ = &mut begin => panic!("Backup started before the prior writer committed"),
        _ = tokio::time::sleep(Duration::from_millis(100)) => {},
    }
    writer
        .commit()
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    let (tx, backup) = begin.await?;
    let saved = backup_program(&backup.expect("durable backup")).await?;
    assert_eq!(saved.summary.title, "Saved while import was starting");
    assert_eq!(saved.summary.revision, program.summary.revision);
    tx.rollback()
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    pool.close().await;
    Ok(())
}

#[tokio::test]
async fn replacement_rechecks_unportable_state_after_preview() -> Result<()> {
    let (directory, pool, database, program, preview_id) = setup().await?;
    let activity_id = uuid::Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO learning_practical_activities(id,program_id,lesson_id,kind,title,brief,status,practice_mode,allowed_aids_json,outcome_ids_json,source_version_ids_json,rubric_json,runtime_kind,generator_model,revision,created_at,updated_at) VALUES(?,?,?,'project','Protected project','A project with a private evaluator','ready','practice','[]','[]','[]','[]','none','test-model',0,1,1)")
        .bind(&activity_id).bind(&program.summary.id).bind(&program.modules[0].lessons[0].id)
        .execute(&pool).await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    sqlx::query("INSERT INTO learning_practical_files(activity_id,ordinal,path,role,content,content_sha256,editable) VALUES(?,0,'checks/test.sh','check','assertion','private-check-hash',0)")
        .bind(&activity_id).execute(&pool).await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    let error = match prepare_apply(
        &database,
        directory.path(),
        &preview_id,
        &program.summary.id,
        true,
    )
    .await
    {
        Ok(_) => panic!("Replacement must refuse newly added unportable data"),
        Err(error) => error,
    };
    assert!(error.to_string().contains("hidden practical evaluators"));
    assert_eq!(
        LearningRepository::new(database.clone())
            .get(&program.summary.id)
            .await?
            .summary
            .title,
        program.summary.title
    );
    pool.close().await;
    Ok(())
}

async fn exercise_activity(pool: &SqlitePool, program: &LearningProgramDto) -> Result<String> {
    let activity_id = uuid::Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO learning_practical_activities(id,program_id,lesson_id,kind,title,brief,status,practice_mode,allowed_aids_json,outcome_ids_json,source_version_ids_json,rubric_json,runtime_kind,generator_model,revision,created_at,updated_at) VALUES(?,?,?,'exercise','Two Sum','Solve two sum','ready','practice','[]','[]','[]','[]','none','test-model',0,1,1)")
        .bind(&activity_id)
        .bind(&program.summary.id)
        .bind(&program.modules[0].lessons[0].id)
        .execute(pool)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    Ok(activity_id)
}

async fn lab_draft(pool: &SqlitePool, program_id: &str, activity_id: &str) -> Result<()> {
    sqlx::query("INSERT INTO learning_practical_drafts(program_id,activity_id,activity_revision,draft_revision,files_json,updated_at) VALUES(?,?,0,1,'[\"half done\"]',10)")
        .bind(program_id)
        .bind(activity_id)
        .execute(pool)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    Ok(())
}

async fn section(pool: &SqlitePool, lesson_id: &str) -> Result<()> {
    sqlx::query("INSERT INTO learning_blocks(lesson_id,ordinal,kind,title,body,source_ids_json) VALUES(?,0,'explanation','Intro','As written','[]')")
        .bind(lesson_id)
        .execute(pool)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    Ok(())
}

/// The lesson's plan entry, changed once, for the course's current outline.
async fn edited_plan(pool: &SqlitePool, program_id: &str, lesson_id: &str) -> Result<()> {
    sqlx::query("INSERT INTO learning_course_plan_lessons(program_id,outline_revision,lesson_id,entry_json,entry_revision,created_at) SELECT id,content_revision,?,'\"changed\"',2,10 FROM learning_programs WHERE id=?")
        .bind(lesson_id)
        .bind(program_id)
        .execute(pool)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    sqlx::query("INSERT INTO learning_course_plan_entry_history(program_id,outline_revision,lesson_id,entry_revision,entry_json,replaced_at) SELECT id,content_revision,?,1,'\"first\"',20 FROM learning_programs WHERE id=?")
        .bind(lesson_id)
        .bind(program_id)
        .execute(pool)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    Ok(())
}

/// The entries the current outline has, then the ones that changes replaced.
async fn plan(pool: &SqlitePool, program_id: &str) -> Result<Vec<String>> {
    Ok(sqlx::query_scalar("SELECT json_extract(e.entry_json,'$') || ' ' || e.entry_revision FROM (SELECT program_id,outline_revision,entry_json,entry_revision FROM learning_course_plan_lessons UNION ALL SELECT program_id,outline_revision,entry_json,entry_revision FROM learning_course_plan_entry_history) e JOIN learning_programs p ON p.id=e.program_id AND p.content_revision=e.outline_revision WHERE p.id=? ORDER BY e.entry_revision DESC")
        .bind(program_id)
        .fetch_all(pool)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?)
}

/// A waiting finding on the whole lesson and a kept one on its first section.
async fn teaching_findings(pool: &SqlitePool, lesson_id: &str) -> Result<()> {
    sqlx::query("INSERT INTO learning_lesson_teaching_findings(lesson_id,finding_key,kind,site,unit_index,unit_title,unit_sha256,note,repairs,state,found_at,kept_at) VALUES(?1,'teaching:lesson','teaching','lesson',NULL,'Lesson','sha','Clarify',0,'waiting',10,NULL),(?1,'teaching:section-0','teaching','section',0,'Intro','sha','Clarify',0,'kept',10,11)")
        .bind(lesson_id)
        .execute(pool)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    Ok(())
}

async fn findings(pool: &SqlitePool, lesson_id: &str) -> Result<Vec<String>> {
    Ok(sqlx::query_scalar("SELECT site || ' ' || state FROM learning_lesson_teaching_findings WHERE lesson_id=? ORDER BY site")
        .bind(lesson_id)
        .fetch_all(pool)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?)
}

/// Replaces the course with the pack at `path`; the preview's warnings.
async fn replace_with(packs: &LearningPackRepository, path: &str) -> Result<Vec<String>> {
    let preview_id = uuid::Uuid::new_v4().to_string();
    let previewed = packs
        .preview(&PreviewLearningPackImportRequestDto {
            operation_id: uuid::Uuid::new_v4().to_string(),
            preview_id: preview_id.clone(),
            source_path: path.to_string(),
            conflict_policy: LearningPackConflictPolicy::ReplaceAfterBackup,
        })
        .await?;
    let preview = previewed
        .import_previews
        .iter()
        .find(|preview| preview.id == preview_id)
        .expect("replace preview");
    assert!(preview.can_apply, "{:?}", preview.conflicts);
    packs
        .apply(&crate::portability_dto::ApplyLearningPackImportRequestDto {
            operation_id: uuid::Uuid::new_v4().to_string(),
            preview_id,
            expected_root_sha256: preview.manifest.root_sha256.clone(),
        })
        .await?;
    Ok(preview.warnings.clone())
}

#[tokio::test]
async fn replacement_puts_the_learners_records_back() -> Result<()> {
    let (directory, pool, database, program, _preview_id) = setup().await?;
    let program_id = &program.summary.id;
    let lesson_id = &program.modules[0].lessons[0].id;
    let activity_id = exercise_activity(&pool, &program).await?;
    section(&pool, lesson_id).await?;
    let packs = LearningPackRepository::new(
        database.clone(),
        directory.path().join("learning-packs"),
        directory.path().to_path_buf(),
    );
    let exported = packs
        .export(&ExportLearningPackRequestDto {
            operation_id: uuid::Uuid::new_v4().to_string(),
            program_id: program_id.clone(),
            options: BACKUP_OPTIONS,
        })
        .await?;

    edited_plan(&pool, program_id, lesson_id).await?;
    teaching_findings(&pool, lesson_id).await?;
    sqlx::query("INSERT INTO learning_practice_fits(program_id,kind,basis,fits,reason,model,decided_at) VALUES(?,'build','basis',1,'Fits','test-model',10)")
        .bind(program_id)
        .execute(&pool)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    sqlx::query("INSERT INTO learning_practice_profiles(program_id,details,revision,updated_at) VALUES(?,'Rust interview',1,10)")
        .bind(program_id)
        .execute(&pool)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    sqlx::query("INSERT INTO learning_drill_lesson_schedules(program_id,lesson_id,stability,difficulty,last_reviewed_at,due_at,interval_days,review_count,lapses) VALUES(?,?,2.5,5.0,10,20,3,4,1)")
        .bind(program_id)
        .bind(lesson_id)
        .execute(&pool)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    let drill_id = uuid::Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO learning_drills(id,language,title,domain,program_id,lesson_id,spec_json,clean_files_json,files_json,key_json,evidence_json,model,status,created_at) VALUES(?,'python','Drill','queues',?,?,'{}','[]','[]','{}','{}','test-model','ready',10)")
        .bind(&drill_id)
        .bind(program_id)
        .bind(lesson_id)
        .execute(&pool)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    lab_draft(&pool, program_id, &activity_id).await?;
    // Written after the export, so the pack cannot take this draft back.
    let newer_activity = exercise_activity(&pool, &program).await?;
    lab_draft(&pool, program_id, &newer_activity).await?;

    let warnings = replace_with(&packs, &exported.exports[0].destination_path).await?;
    assert!(
        warnings
            .iter()
            .any(|w| w.starts_with("1 unsaved lab draft cannot be put back")),
        "{warnings:?}"
    );
    assert!(
        !warnings.iter().any(|w| w.contains("course plan")),
        "{warnings:?}"
    );

    let details: String =
        sqlx::query_scalar("SELECT details FROM learning_practice_profiles WHERE program_id=?")
            .bind(program_id)
            .fetch_one(&pool)
            .await
            .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    assert_eq!(details, "Rust interview");
    let reviews: i64 = sqlx::query_scalar(
        "SELECT review_count FROM learning_drill_lesson_schedules WHERE program_id=? AND lesson_id=?",
    )
    .bind(program_id)
    .bind(lesson_id)
    .fetch_one(&pool)
    .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    assert_eq!(reviews, 4);
    let drill: (Option<String>, Option<String>) =
        sqlx::query_as("SELECT program_id,lesson_id FROM learning_drills WHERE id=?")
            .bind(&drill_id)
            .fetch_one(&pool)
            .await
            .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    assert_eq!(drill, (Some(program_id.clone()), Some(lesson_id.clone())));
    let drafts: Vec<(String, String)> = sqlx::query_as(
        "SELECT activity_id,files_json FROM learning_practical_drafts WHERE program_id=?",
    )
    .bind(program_id)
    .fetch_all(&pool)
    .await
    .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    assert_eq!(drafts, [(activity_id, "[\"half done\"]".to_string())]);
    assert_eq!(
        findings(&pool, lesson_id).await?,
        ["lesson waiting", "section kept"]
    );
    assert_eq!(plan(&pool, program_id).await?, ["changed 2", "first 1"]);
    let fits: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM learning_practice_fits WHERE program_id=?")
            .bind(program_id)
            .fetch_one(&pool)
            .await
            .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    assert_eq!(fits, 0, "whether practice fits is decided again");
    pool.close().await;
    Ok(())
}

#[tokio::test]
async fn replacement_lets_go_of_findings_and_a_plan_for_what_the_pack_changes() -> Result<()> {
    let (directory, pool, database, program, _preview_id) = setup().await?;
    let program_id = &program.summary.id;
    let lesson_id = &program.modules[0].lessons[0].id;
    section(&pool, lesson_id).await?;
    let packs = LearningPackRepository::new(
        database.clone(),
        directory.path().join("learning-packs"),
        directory.path().to_path_buf(),
    );
    let exported = packs
        .export(&ExportLearningPackRequestDto {
            operation_id: uuid::Uuid::new_v4().to_string(),
            program_id: program_id.clone(),
            options: BACKUP_OPTIONS,
        })
        .await?;
    // Written after the export, so the pack brings the older wording back.
    sqlx::query("UPDATE learning_blocks SET body='Rewritten here' WHERE lesson_id=? AND ordinal=0")
        .bind(lesson_id)
        .execute(&pool)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    sqlx::query("UPDATE learning_lessons SET title='Renamed here' WHERE id=?")
        .bind(lesson_id)
        .execute(&pool)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    edited_plan(&pool, program_id, lesson_id).await?;
    teaching_findings(&pool, lesson_id).await?;

    let warnings = replace_with(&packs, &exported.exports[0].destination_path).await?;
    assert!(
        warnings
            .iter()
            .any(|w| w.starts_with("Replacing discards the course plan")),
        "{warnings:?}"
    );
    assert!(findings(&pool, lesson_id).await?.is_empty());
    assert!(plan(&pool, program_id).await?.is_empty());
    pool.close().await;
    Ok(())
}

async fn refusal(
    database: &Database,
    directory: &Path,
    preview_id: &str,
    program_id: &str,
) -> String {
    prepare_apply(database, directory, preview_id, program_id, true)
        .await
        .err()
        .expect("replace is refused")
        .to_string()
}

#[tokio::test]
async fn replacement_refuses_work_that_no_pack_can_restore() -> Result<()> {
    let (directory, pool, database, program, preview_id) = setup().await?;
    let program_id = &program.summary.id;
    let activity_id = exercise_activity(&pool, &program).await?;
    let session_id = uuid::Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO learning_simulation_sessions(id,program_id,activity_id,activity_revision,activity_snapshot_json,operation_id,payload_hash,learner_role,counterpart_role,status,created_at,updated_at) VALUES(?,?,?,0,'{}',?,'hash','candidate','interviewer','active',1,1)")
        .bind(&session_id)
        .bind(program_id)
        .bind(&activity_id)
        .bind(uuid::Uuid::new_v4().to_string())
        .execute(&pool)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    sqlx::query("INSERT INTO learning_exercise_sessions(id,program_id,activity_id,kind,form,setting,stage,draft_json,created_at) VALUES(?,?,?,'code','build','coached','understand','{}',1)")
        .bind(&session_id)
        .bind(program_id)
        .bind(&activity_id)
        .execute(&pool)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    let error = refusal(&database, directory.path(), &preview_id, program_id).await;
    assert!(error.contains("exercise sessions"), "{error}");
    pool.close().await;
    Ok(())
}

#[tokio::test]
async fn an_in_place_edit_during_the_backup_forces_a_new_backup() -> Result<()> {
    let (directory, pool, database, program, preview_id) = setup().await?;
    let deck_id = uuid::Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO study_decks(id,title,focus,study_goal,model_name,created_at) VALUES(?,'Course Deck','','','test-model',1)",
    )
    .bind(&deck_id)
    .execute(&pool)
    .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    sqlx::query(
        "INSERT INTO learning_memory(program_id,journal_id,deck_id,created_at) VALUES(?,NULL,?,1)",
    )
    .bind(&program.summary.id)
    .bind(&deck_id)
    .execute(&pool)
    .await
    .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    sqlx::query("INSERT INTO study_cards(id,deck_id,question,answer,options_json,correct_index,explanation,source_json,topic,due_at) VALUES(?,?,'Why?','Because','[]',0,'Explained','{}','topic',0)")
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(&deck_id)
        .execute(&pool)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;

    // An update adds no row, so only the content tells the two states apart.
    let mut writer = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    sqlx::query("UPDATE study_cards SET suspended=1 WHERE deck_id=?")
        .bind(&deck_id)
        .execute(&mut *writer)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    let begin = prepare_apply(
        &database,
        directory.path(),
        &preview_id,
        &program.summary.id,
        true,
    );
    tokio::pin!(begin);
    tokio::select! {
        _ = &mut begin => panic!("Replacement started before the prior writer committed"),
        _ = tokio::time::sleep(Duration::from_millis(100)) => {},
    }
    writer
        .commit()
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    let (tx, backup) = begin.await?;
    let bytes = tokio::fs::read(backup.expect("durable backup").destination_path).await?;
    let decoded = decode_learning_pack(&bytes)?;
    let path = format!(
        "{}study_cards.json",
        crate::pack::sections::EVIDENCE_TABLE_PREFIX
    );
    let cards: serde_json::Value = serde_json::from_slice(&decoded.entries[&path])?;
    assert_eq!(cards["rows"][0]["suspended"], 1);
    tx.rollback()
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    pool.close().await;
    Ok(())
}

#[tokio::test]
async fn replacement_preserves_local_study_deck_target_date() -> Result<()> {
    let (directory, pool, database, program, _preview_id) = setup().await?;
    let deck_id = uuid::Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO study_decks(id,title,focus,study_goal,model_name,created_at) VALUES(?,'Course Deck','','','test-model',1)",
    )
    .bind(&deck_id)
    .execute(&pool)
    .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    sqlx::query(
        "INSERT INTO learning_memory(program_id,journal_id,deck_id,created_at) VALUES(?,NULL,?,1)",
    )
    .bind(&program.summary.id)
    .bind(&deck_id)
    .execute(&pool)
    .await
    .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    sqlx::query("INSERT INTO study_deck_targets(deck_id,target_at) VALUES(?,1900000000)")
        .bind(&deck_id)
        .execute(&pool)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;

    let packs = LearningPackRepository::new(
        database.clone(),
        directory.path().join("learning-packs"),
        directory.path().to_path_buf(),
    );
    let exported = packs
        .export(&ExportLearningPackRequestDto {
            operation_id: uuid::Uuid::new_v4().to_string(),
            program_id: program.summary.id.clone(),
            options: LearningPackExportOptionsDto {
                include_evidence: true,
                include_practical_artifacts: false,
                include_source_bodies: false,
                source_body_redistribution_confirmed: false,
            },
        })
        .await?;
    let preview_id = uuid::Uuid::new_v4().to_string();
    let previewed = packs
        .preview(&PreviewLearningPackImportRequestDto {
            operation_id: uuid::Uuid::new_v4().to_string(),
            preview_id: preview_id.clone(),
            source_path: exported.exports[0].destination_path.clone(),
            conflict_policy: LearningPackConflictPolicy::ReplaceAfterBackup,
        })
        .await?;
    let preview = previewed
        .import_previews
        .iter()
        .find(|p| p.id == preview_id)
        .expect("replace preview");
    assert!(preview.can_apply);
    packs
        .apply(&crate::portability_dto::ApplyLearningPackImportRequestDto {
            operation_id: uuid::Uuid::new_v4().to_string(),
            preview_id,
            expected_root_sha256: preview.manifest.root_sha256.clone(),
        })
        .await?;

    let restored_target: Option<i64> =
        sqlx::query_scalar("SELECT target_at FROM study_deck_targets WHERE deck_id=?")
            .bind(&deck_id)
            .fetch_optional(&pool)
            .await
            .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    assert_eq!(restored_target, Some(1900000000));
    pool.close().await;
    Ok(())
}

#[tokio::test]
async fn practical_export_and_import_preserves_scope_detail_and_strips_hidden_snapshots(
) -> Result<()> {
    let (directory, pool, database, program, _preview_id) = setup().await?;
    let lesson_id = &program.modules[0].lessons[0].id;
    let activity_id = uuid::Uuid::new_v4().to_string();
    let run_id = uuid::Uuid::new_v4().to_string();
    let op_id = uuid::Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO learning_practical_activities(id,program_id,lesson_id,kind,title,brief,status,practice_mode,allowed_aids_json,outcome_ids_json,source_version_ids_json,rubric_json,runtime_kind,generator_model,revision,created_at,updated_at) VALUES(?,?,?,'exercise','Two Sum','Solve two sum','ready','practice','[]','[]','[]','[]','none','test-model',1,1,1)")
        .bind(&activity_id)
        .bind(&program.summary.id)
        .bind(lesson_id)
        .execute(&pool)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    let private_snapshot = serde_json::json!({
        "title": "Two Sum",
        "workspaceOwnerToken": "secret-token",
        "files": [
            {"path": "solution.py", "role": "starter", "content": "def solve(): pass"},
            {"path": "checks.py", "role": "check", "content": "SECRET_CHECK"},
            {"path": "problem/problem.json", "role": "reference", "content": "SECRET_PROBLEM"}
        ]
    })
    .to_string();
    let detail_json = serde_json::json!({
        "caseId": "example-1",
        "category": "basic",
        "visibility": "example",
        "scale": false,
        "mine": false,
        "status": "passed",
        "args": ["[1,2]"],
        "expected": "3",
        "actual": "3",
        "printed": null,
        "error": null,
        "elapsedMs": 4
    })
    .to_string();
    sqlx::query("INSERT INTO learning_practical_runs(id,program_id,activity_id,activity_revision,activity_snapshot_json,practice_session_id,exercise_session_id,scope,operation_id,payload_hash,engine,image_id,status,learner_files_json,stdout,stderr,output_truncated,exit_code,duration_ms,check_results_json,created_at,completed_at) VALUES(?,?,?,?,?,NULL,NULL,'shown',?,'hash',NULL,NULL,'passed','[]','','',0,0,10,'[]',2,3)")
        .bind(&run_id)
        .bind(&program.summary.id)
        .bind(&activity_id)
        .bind(1_i64)
        .bind(&private_snapshot)
        .bind(&op_id)
        .execute(&pool)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    sqlx::query("INSERT INTO learning_practical_run_checks(run_id,ordinal,name,status,message,duration_ms,detail_json) VALUES(?,0,'example-1','passed','ok',4,?)")
        .bind(&run_id)
        .bind(&detail_json)
        .execute(&pool)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;

    let packs = LearningPackRepository::new(
        database.clone(),
        directory.path().join("learning-packs"),
        directory.path().to_path_buf(),
    );
    let exported = packs
        .export(&ExportLearningPackRequestDto {
            operation_id: uuid::Uuid::new_v4().to_string(),
            program_id: program.summary.id.clone(),
            options: LearningPackExportOptionsDto {
                include_evidence: false,
                include_practical_artifacts: true,
                include_source_bodies: false,
                source_body_redistribution_confirmed: false,
            },
        })
        .await?;
    let pack_path = exported.exports[0].destination_path.clone();
    let decoded = decode_learning_pack(&tokio::fs::read(&pack_path).await?)?;
    let practical_raw = String::from_utf8(
        decoded
            .entries
            .get(crate::pack::sections::PRACTICAL_ENTRY)
            .expect("practical entry")
            .clone(),
    )
    .expect("utf-8 practical entry");
    assert!(!practical_raw.contains("SECRET_CHECK"));
    assert!(!practical_raw.contains("SECRET_PROBLEM"));
    assert!(!practical_raw.contains("secret-token"));
    assert!(!practical_raw.contains("workspaceOwnerToken"));

    let preview_id = uuid::Uuid::new_v4().to_string();
    let previewed = packs
        .preview(&PreviewLearningPackImportRequestDto {
            operation_id: uuid::Uuid::new_v4().to_string(),
            preview_id: preview_id.clone(),
            source_path: pack_path,
            conflict_policy: LearningPackConflictPolicy::CreateCopy,
        })
        .await?;
    let preview = previewed
        .import_previews
        .iter()
        .find(|p| p.id == preview_id)
        .expect("copy preview");
    assert!(preview.can_apply);
    let applied = packs
        .apply(&crate::portability_dto::ApplyLearningPackImportRequestDto {
            operation_id: uuid::Uuid::new_v4().to_string(),
            preview_id,
            expected_root_sha256: preview.manifest.root_sha256.clone(),
        })
        .await?;
    let copy_program_id = applied.program_id;
    let restored: (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT r.scope, c.detail_json FROM learning_practical_runs r JOIN learning_practical_run_checks c ON c.run_id=r.id WHERE r.program_id=?",
    )
    .bind(&copy_program_id)
    .fetch_one(&pool)
    .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    assert_eq!(restored.0.as_deref(), Some("shown"));
    assert!(restored
        .1
        .as_deref()
        .is_some_and(|json| json.contains("\"caseId\":\"example-1\"")));
    pool.close().await;
    Ok(())
}
