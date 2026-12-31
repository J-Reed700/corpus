//! The tables the Verifier audit reads and writes: `learning_lesson_audits`
//! and the lesson's quiz bank.

use serde_json::{json, Value};
use sqlx::Row;

use sourcework_core::shared::error::{AppError, Result};
use sourcework_runtime::persistence::Database;

use super::runs::{AuditRun, BatchRecord, CourseAuditUsage, RunKey, RunState};
use crate::persistence::{decode, encode};

pub(super) async fn latest_run(database: &Database, lesson_id: &str) -> Result<Option<AuditRun>> {
    let mut read = database.begin_read().await?;
    let row = sqlx::query(
        "SELECT * FROM learning_lesson_audits WHERE lesson_id=? \
         ORDER BY started_at DESC, rowid DESC LIMIT 1",
    )
    .bind(lesson_id)
    .fetch_optional(&mut *read)
    .await
    .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    read.commit().await?;
    row.map(|row| run_from_row(&row)).transpose()
}

pub(super) async fn course_usage(
    database: &Database,
    program_id: &str,
) -> Result<CourseAuditUsage> {
    let mut read = database.begin_read().await?;
    let row = sqlx::query(
        "SELECT count(*) AS audits, coalesce(sum(a.input_tokens),0) AS input_tokens, \
         coalesce(sum(a.output_tokens),0) AS output_tokens \
         FROM learning_lesson_audits a \
         JOIN learning_lesson_reviews r ON r.lesson_id=a.lesson_id WHERE r.program_id=?",
    )
    .bind(program_id)
    .fetch_one(&mut *read)
    .await
    .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    read.commit().await?;
    let count = |column: &str| u64::try_from(row.get::<i64, _>(column)).unwrap_or_default();
    Ok(CourseAuditUsage {
        audits: count("audits"),
        input_tokens: count("input_tokens"),
        output_tokens: count("output_tokens"),
    })
}

fn run_from_row(row: &sqlx::sqlite::SqliteRow) -> Result<AuditRun> {
    let tokens = |column: &str| u64::try_from(row.get::<i64, _>(column)).unwrap_or_default();
    Ok(AuditRun {
        key: RunKey {
            lesson_id: row.get("lesson_id"),
            draft_sha256: row.get("draft_sha256"),
            verifier_model: row.get("verifier_model"),
        },
        policy: row.get("policy"),
        state: RunState::from_column(row.get("state"))?,
        batches: decode(row.get("batches_json"))?,
        input_tokens: tokens("input_tokens"),
        output_tokens: tokens("output_tokens"),
        started_at: row.get("started_at"),
        finished_at: row.get("finished_at"),
    })
}

fn signed(tokens: u64) -> i64 {
    i64::try_from(tokens).unwrap_or(i64::MAX)
}

/// Opens the run for `key`, or reopens it keeping its batches, as running,
/// and returns it.
pub(super) async fn open_run(
    database: &Database,
    key: &RunKey,
    policy: &str,
    at: i64,
) -> Result<AuditRun> {
    let mut tx = database.begin_write().await?;
    sqlx::query(
        "INSERT INTO learning_lesson_audits \
         (lesson_id, draft_sha256, verifier_model, policy, state, batches_json, started_at) \
         VALUES (?, ?, ?, ?, 'running', '[]', ?) \
         ON CONFLICT(lesson_id, draft_sha256, verifier_model) \
         DO UPDATE SET state='running', policy=excluded.policy, finished_at=NULL",
    )
    .bind(&key.lesson_id)
    .bind(&key.draft_sha256)
    .bind(&key.verifier_model)
    .bind(policy)
    .bind(at)
    .execute(&mut *tx)
    .await
    .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    let row = sqlx::query(
        "SELECT * FROM learning_lesson_audits \
         WHERE lesson_id=? AND draft_sha256=? AND verifier_model=?",
    )
    .bind(&key.lesson_id)
    .bind(&key.draft_sha256)
    .bind(&key.verifier_model)
    .fetch_optional(&mut *tx)
    .await
    .map_err(sourcework_runtime::persistence::PersistenceError::from)?
    .ok_or_else(|| AppError::Database("the audit row was not written".into()))?;
    let run = run_from_row(&row)?;
    tx.commit().await?;
    Ok(run)
}

pub(super) async fn append_batch(
    database: &Database,
    key: &RunKey,
    batch: &BatchRecord,
) -> Result<()> {
    let mut tx = database.begin_write().await?;
    let written = sqlx::query(
        "UPDATE learning_lesson_audits \
         SET batches_json=json_insert(batches_json, '$[#]', json(?)), \
             input_tokens=input_tokens+?, output_tokens=output_tokens+? \
         WHERE lesson_id=? AND draft_sha256=? AND verifier_model=?",
    )
    .bind(encode(batch)?)
    .bind(signed(batch.input_tokens))
    .bind(signed(batch.output_tokens))
    .bind(&key.lesson_id)
    .bind(&key.draft_sha256)
    .bind(&key.verifier_model)
    .execute(&mut *tx)
    .await
    .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    if written.rows_affected() == 0 {
        return Err(AppError::NotFound("The lesson's audit is gone".into()));
    }
    tx.commit().await?;
    Ok(())
}

pub(super) async fn finish_run(
    database: &Database,
    key: &RunKey,
    state: RunState,
    at: i64,
) -> Result<()> {
    let mut tx = database.begin_write().await?;
    sqlx::query(
        "UPDATE learning_lesson_audits SET state=?, finished_at=? \
         WHERE lesson_id=? AND draft_sha256=? AND verifier_model=?",
    )
    .bind(state.as_str())
    .bind(at)
    .bind(&key.lesson_id)
    .bind(&key.draft_sha256)
    .bind(&key.verifier_model)
    .execute(&mut *tx)
    .await
    .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    tx.commit().await?;
    Ok(())
}

/// The lesson's own reviewed questions in its quiz bank, in the shape the
/// draft holds them.
pub(super) async fn lesson_questions(
    database: &Database,
    program_id: &str,
    lesson_id: &str,
) -> Result<Vec<Value>> {
    let mut read = database.begin_read().await?;
    let rows = sqlx::query("SELECT c.prompt,c.options_json,k.explanation,k.distractor_rationales_json FROM learning_assessment_candidates c JOIN learning_assessment_answer_keys k ON k.candidate_id=c.id WHERE c.program_id=? AND c.lesson_id=? AND c.origin IN ('lesson','migrated') ORDER BY c.rowid")
        .bind(program_id)
        .bind(lesson_id)
        .fetch_all(&mut *read)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    read.commit().await?;
    rows.into_iter()
        .map(|row| {
            let options_raw: String = row.get("options_json");
            let options: Value = serde_json::from_str(&options_raw).map_err(|error| {
                AppError::Database(format!(
                    "Corrupt quiz options JSON in audit repository: {error}"
                ))
            })?;
            let rationales_raw: String = row.get("distractor_rationales_json");
            let rationales: Value = serde_json::from_str(&rationales_raw).map_err(|error| {
                AppError::Database(format!(
                    "Corrupt distractor rationales JSON in audit repository: {error}"
                ))
            })?;
            Ok(json!({
                "prompt": row.get::<String, _>("prompt"),
                "options": options,
                "explanation": row.get::<String, _>("explanation"),
                "rationales": rationales,
            }))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn lesson_questions_propagates_corrupt_json_instead_of_defaulting() {
        let pool = sourcework_runtime::testing::sqlite::migrated_in_memory()
            .await
            .expect("migrated test db");
        sqlx::query(
            "INSERT INTO learning_programs(\
                id,title,goal,status,revision,prior_knowledge,minutes_per_session,model_name,created_at\
             ) VALUES('p1','T','G','active',0,'',30,'test-model',0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO learning_modules(id,program_id,ordinal,title,summary,outcomes_json) \
             VALUES('m1','p1',0,'M','S','[]')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO learning_lessons(\
                id,program_id,module_id,ordinal,title,objective,estimated_minutes,preparation\
             ) VALUES('l1','p1','m1',0,'L','O',10,'ready')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO learning_outcome_definitions(\
                id,program_id,module_id,lesson_id,title,description,ordinal,created_at\
             ) VALUES('o1','p1','m1','l1','Outcome','Desc',0,0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO learning_assessment_candidates(\
                id,program_id,outcome_id,format,difficulty,prompt,options_json,artifact_kind,\
                rubric_json,source_version_ids_json,authored_by,author_model,content_sha256,\
                created_at,review_status,origin,lesson_id\
             ) VALUES('c1','p1','o1','single_choice',2,'Q?','{not valid json',NULL,\
                '[]','[]','person',NULL,'hash-1',0,'approved','lesson','l1')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO learning_assessment_answer_keys(\
                candidate_id,key_json,explanation,distractor_rationales_json\
             ) VALUES('c1','{\"kind\":\"choice\",\"value\":0}','exp','[]')",
        )
        .execute(&pool)
        .await
        .unwrap();

        let db = Database::new(pool);
        let err = lesson_questions(&db, "p1", "l1").await.unwrap_err();
        assert!(
            matches!(err, AppError::Database(_)),
            "unexpected error: {err:?}"
        );
    }
}
