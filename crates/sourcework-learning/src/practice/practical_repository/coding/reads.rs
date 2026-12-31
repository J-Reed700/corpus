//! Reading coding sessions: one in full, the list, a run's stored detail, and what the Practice page counts as due.
use super::super::{
    decode, parse_run_status, uuid, InternalActivitySnapshot, LearningPracticalRepository,
};
use super::{from_name, parse_row, problem_of, row_on, scope_of, to_u32, verdict_of};
use crate::practical_dto::CaseCheckDetailDto;
use crate::practice::coding::patterns;
use crate::practice::coding::records::{
    SessionBundle, StoredDebrief, StoredEvent, StoredExample, StoredRating, StoredRun,
};
use crate::practice::session::dto::{PracticeDueDto, PracticeSessionSummaryDto};
use sourcework_core::domain::learning::practice::{Scorecard, ScorecardRow};
use sourcework_core::shared::error::{AppError, Result};
use sqlx::{Row, SqliteConnection};

async fn events_on(
    connection: &mut SqliteConnection,
    session_id: &str,
) -> Result<Vec<StoredEvent>> {
    sqlx::query("SELECT ordinal,kind,payload_json,at FROM learning_exercise_session_events WHERE session_id=? ORDER BY ordinal")
        .bind(session_id)
        .fetch_all(&mut *connection)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?
        .iter()
        .map(|row| {
            Ok(StoredEvent {
                ordinal: to_u32(row.get("ordinal"))?,
                kind: row.get("kind"),
                payload: decode(row.get("payload_json"))?,
                at: row.get("at"),
            })
        })
        .collect()
}

async fn examples_on(
    connection: &mut SqliteConnection,
    session_id: &str,
) -> Result<Vec<StoredExample>> {
    sqlx::query("SELECT * FROM learning_coding_examples WHERE session_id=? ORDER BY ordinal")
        .bind(session_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?
        .iter()
        .map(|row| {
            Ok(StoredExample {
                ordinal: to_u32(row.get("ordinal"))?,
                args: decode(row.get("args_json"))?,
                expected: row.get("expected"),
                verdict: verdict_of(row.get("verdict"))?,
                reference_actual: row.get("reference_actual"),
                why_invalid: row.get("why_invalid"),
                catches: decode(row.get("catches_json"))?,
            })
        })
        .collect()
}

async fn runs_on(
    connection: &mut SqliteConnection,
    session_id: &str,
    only: Option<&str>,
) -> Result<Vec<StoredRun>> {
    let rows = sqlx::query("SELECT * FROM learning_practical_runs WHERE exercise_session_id=?1 AND (?2 IS NULL OR id=?2) ORDER BY created_at,rowid")
        .bind(session_id)
        .bind(only)
        .fetch_all(&mut *connection)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let run_ids: Vec<String> = rows.iter().map(|row| row.get("id")).collect();
    let batch_size = sourcework_runtime::persistence::bind_limit::rows_per_statement(1, 0);
    let mut details_by_run: std::collections::HashMap<String, Vec<Option<String>>> =
        std::collections::HashMap::with_capacity(run_ids.len());
    for batch in run_ids.chunks(batch_size) {
        let mut qb = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
            "SELECT run_id, detail_json FROM learning_practical_run_checks WHERE run_id IN (",
        );
        let mut separated = qb.separated(", ");
        for run_id in batch {
            separated.push_bind(run_id);
        }
        qb.push(") ORDER BY run_id, ordinal");
        for check_row in qb
            .build()
            .fetch_all(&mut *connection)
            .await
            .map_err(sourcework_runtime::persistence::PersistenceError::from)?
        {
            let run_id: String = check_row.get("run_id");
            let detail: Option<String> = check_row.get("detail_json");
            details_by_run.entry(run_id).or_default().push(detail);
        }
    }
    let mut runs = Vec::with_capacity(rows.len());
    for row in rows {
        let run_id: String = row.get("id");
        let details = details_by_run.remove(&run_id).unwrap_or_default();
        let cases = details
            .iter()
            .flatten()
            .map(|detail| decode::<CaseCheckDetailDto>(detail))
            .collect::<Result<Vec<_>>>()?;
        let scope: Option<String> = row.get("scope");
        runs.push(StoredRun {
            run_id,
            scope: scope_of(
                scope
                    .as_deref()
                    .ok_or_else(|| AppError::Database("A coding run has no scope.".into()))?,
            )?,
            status: parse_run_status(row.get("status"))?,
            stdout: row.get("stdout"),
            stderr: row.get("stderr"),
            duration_ms: row.get("duration_ms"),
            files: decode(row.get("learner_files_json"))?,
            created_at: row.get("created_at"),
            cases,
        });
    }
    Ok(runs)
}

fn points_of(value: i64) -> Result<u8> {
    u8::try_from(value).map_err(|_| AppError::Database("Stored points are out of range.".into()))
}

async fn scorecard_on(
    connection: &mut SqliteConnection,
    session_id: &str,
) -> Result<Option<Scorecard>> {
    let rows = sqlx::query("SELECT * FROM learning_scorecards WHERE session_id=? ORDER BY ordinal")
        .bind(session_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
    if rows.is_empty() {
        return Ok(None);
    }
    let rows = rows
        .iter()
        .map(|row| {
            Ok(ScorecardRow {
                criterion_id: row.get("criterion_id"),
                title: row.get("title"),
                status: from_name(row.get("status"))?,
                points: row
                    .get::<Option<i64>, _>("points")
                    .map(points_of)
                    .transpose()?,
                max_points: points_of(row.get("max_points"))?,
                evidence: decode(row.get("evidence_json"))?,
                feedback: row.get("feedback"),
                next_step: row.get("next_step"),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Some(Scorecard { rows }))
}

async fn debrief_on(
    connection: &mut SqliteConnection,
    session_id: &str,
) -> Result<Option<StoredDebrief>> {
    sqlx::query("SELECT approach,complexity,ratings_json,model FROM learning_exercise_debriefs WHERE session_id=?")
        .bind(session_id)
        .fetch_optional(&mut *connection)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?
        .map(|row| {
            Ok(StoredDebrief {
                approach: row.get("approach"),
                complexity: row.get("complexity"),
                ratings: decode::<Vec<StoredRating>>(row.get("ratings_json"))?,
                model: row.get("model"),
            })
        })
        .transpose()
}

impl LearningPracticalRepository {
    /// Everything stored about one session, read in one transaction.
    pub async fn coding_session(
        &self,
        program_id: &str,
        session_id: &str,
    ) -> Result<SessionBundle> {
        uuid(session_id, "coding session")?;
        let mut tx = self.db.begin_read().await?;
        let row = row_on(&mut tx, program_id, session_id).await?;
        let snapshot: String = sqlx::query_scalar(
            "SELECT activity_snapshot_json FROM learning_simulation_sessions WHERE id=?",
        )
        .bind(session_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
        let activity: InternalActivitySnapshot = decode(&snapshot)?;
        let bundle = SessionBundle {
            problem: problem_of(&activity)?,
            lesson_id: activity.lesson_id.clone(),
            title: activity.title.clone(),
            activity_revision: activity.revision,
            events: events_on(&mut tx, session_id).await?,
            examples: examples_on(&mut tx, session_id).await?,
            runs: runs_on(&mut tx, session_id, None).await?,
            turns: LearningPracticalRepository::simulation_turns_on(
                &mut tx, program_id, session_id,
            )
            .await?,
            scorecard: scorecard_on(&mut tx, session_id).await?,
            debrief: debrief_on(&mut tx, session_id).await?,
            row,
        };
        tx.commit().await?;
        Ok(bundle)
    }

    /// A run of the session with the full result of each case.
    pub async fn coding_run(
        &self,
        program_id: &str,
        session_id: &str,
        run_id: &str,
    ) -> Result<StoredRun> {
        uuid(session_id, "coding session")?;
        let mut tx = self.db.begin_read().await?;
        row_on(&mut tx, program_id, session_id).await?;
        let run = runs_on(&mut tx, session_id, Some(run_id))
            .await?
            .into_iter()
            .next()
            .ok_or_else(|| AppError::NotFound("Run not found".into()))?;
        tx.commit().await?;
        Ok(run)
    }

    /// The program's coding sessions, newest first.
    pub async fn list_coding_sessions(
        &self,
        program_id: &str,
    ) -> Result<Vec<PracticeSessionSummaryDto>> {
        uuid(program_id, "program")?;
        let mut tx = self.db.begin_read().await?;
        let rows = sqlx::query(
            "WITH last_submits AS (\
                SELECT e.session_id, e.payload_json, \
                       ROW_NUMBER() OVER (PARTITION BY e.session_id ORDER BY e.ordinal DESC) AS rn \
                FROM learning_exercise_session_events e \
                JOIN learning_exercise_sessions s ON s.id = e.session_id \
                WHERE s.program_id = ? \
                  AND e.kind = 'check' \
                  AND json_extract(e.payload_json, '$.scope') = 'all'\
             ) \
             SELECT s.*, a.title AS title, ls.payload_json AS last_submit_payload_json \
             FROM learning_exercise_sessions s \
             JOIN learning_practical_activities a ON a.id = s.activity_id \
             LEFT JOIN last_submits ls ON ls.session_id = s.id AND ls.rn = 1 \
             WHERE s.program_id = ? \
             ORDER BY s.created_at DESC, s.id DESC",
        )
        .bind(program_id)
        .bind(program_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
        let mut summaries = Vec::with_capacity(rows.len());
        for row in rows {
            let session = parse_row(&row)?;
            let last_submit: Option<String> = row
                .try_get("last_submit_payload_json")
                .map_err(sourcework_runtime::persistence::PersistenceError::from)?;
            let counts = last_submit
                .as_deref()
                .map(decode::<serde_json::Value>)
                .transpose()?;
            let count = |key: &str| {
                counts
                    .as_ref()
                    .and_then(|value| value.get(key))
                    .and_then(serde_json::Value::as_u64)
                    .and_then(|number| u32::try_from(number).ok())
            };
            summaries.push(PracticeSessionSummaryDto {
                passed: count("passed"),
                total: count("total"),
                title: row.get("title"),
                finished: session.finished_at.is_some(),
                session_id: session.id,
                activity_id: session.activity_id,
                kind: session.kind.as_str().to_owned(),
                form: session.form,
                setting: session.setting,
                stage: session.stage,
                created_at: session.created_at,
                finished_at: session.finished_at,
            });
        }
        tx.commit().await?;
        Ok(summaries)
    }

    /// Whether anything but the draft changed after `since`: a run, a stage move or a learner turn.
    pub async fn coding_worked_since(&self, session_id: &str, since: i64) -> Result<bool> {
        uuid(session_id, "coding session")?;
        let mut tx = self.db.begin_read().await?;
        let worked: i64 = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM learning_exercise_session_events WHERE session_id=?1 AND kind IN ('check','stage') AND at>?2) OR EXISTS(SELECT 1 FROM learning_simulation_turns WHERE session_id=?1 AND speaker='learner' AND created_at>?2)",
        )
        .bind(session_id)
        .bind(since)
        .fetch_one(&mut *tx)
        .await.map_err(sourcework_runtime::persistence::PersistenceError::from)?;
        tx.commit().await?;
        Ok(worked == 1)
    }

    /// What the Practice page counts as due: coding patterns and the drills'. Coding items are listed only when
    /// `code_fits`, the course's fit as `practice_fit` decided it.
    pub async fn practice_due(
        &self,
        program_id: &str,
        now: i64,
        code_fits: bool,
    ) -> Result<PracticeDueDto> {
        uuid(program_id, "program")?;
        let mut tx = self.db.begin_read().await?;
        let due = patterns::practice_due_in(&mut tx, program_id, now, code_fits).await?;
        tx.commit().await?;
        Ok(due)
    }
}
