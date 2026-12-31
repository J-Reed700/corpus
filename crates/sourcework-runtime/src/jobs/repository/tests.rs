#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::super::{Backoff, Deferral, JobStatus, NewJob, StagedResult};
use super::{JobStore, ERROR_LIMIT, JOB_COLUMNS};
use sourcework_core::shared::error::Result;
use crate::persistence::Database;
use serde_json::json;
use sqlx::Row;
use std::collections::BTreeSet;

const KIND: &str = "test.repo";

async fn database() -> Database {
    Database::new(
        crate::testing::sqlite::migrated_in_memory()
            .await
            .unwrap(),
    )
}

fn job(operation: &str, subject: Option<&str>) -> NewJob {
    NewJob {
        kind: KIND.into(),
        subject_id: subject.map(Into::into),
        operation_id: operation.into(),
        payload_hash: format!("hash-{operation}"),
        requested: json!({"op": operation}),
        progress_total: 2,
        message: "Queued".into(),
    }
}

#[tokio::test]
async fn job_columns_stay_aligned_with_jobs_table_schema() -> Result<()> {
    let db = database().await;
    let mut read = db.begin_read().await?;
    let rows = sqlx::query("PRAGMA table_info(jobs)")
        .fetch_all(&mut *read)
        .await.map_err(crate::persistence::PersistenceError::from)?;
    read.commit().await?;

    let actual: BTreeSet<String> = rows.iter().map(|r| r.get::<String, _>("name")).collect();
    let mut expected: BTreeSet<String> = JOB_COLUMNS.iter().map(|&c| c.to_owned()).collect();
    // Internal scheduler/recovery columns not exposed on JobRecord.
    for internal in ["saved_work", "recovery_mark", "unsaved_starts"] {
        expected.insert(internal.to_owned());
    }
    assert_eq!(actual, expected);
    Ok(())
}

#[tokio::test]
async fn full_vs_summary_reads_distinguish_unloaded_from_null_staged_result() -> Result<()> {
    let db = database().await;
    let store = JobStore::new(db.clone());
    let id = store.submit(&job("null-staged", Some("s"))).await?.id;

    assert_eq!(store.get(&id).await?.staged_result, StagedResult::None);
    assert_eq!(
        store.get_summary(&id).await?.staged_result,
        StagedResult::NotLoaded
    );
    Ok(())
}

#[tokio::test]
async fn reset_in_clears_work_records_event_once_and_returns_prior_status() -> Result<()> {
    let db = database().await;
    let store = JobStore::new(db.clone());
    let id = store.submit(&job("reset-op", Some("course"))).await?.id;
    let claimed = store.claim(&id).await?.unwrap();
    assert_eq!(claimed.status, JobStatus::Running);
    assert!(store.put_checkpoint(&id, "k1", &json!({"a": 1})).await?);
    assert!(
        store
            .update_staged(&id, |_| Ok(json!({"draft": "kept"})))
            .await?
    );

    let mut tx = db.begin_write().await?;
    let prev =
        JobStore::reset_in(&mut tx, &id, Some("ended_by_update"), "Preparation reset").await?;
    tx.commit().await?;
    assert_eq!(prev, JobStatus::Running);

    let after = store.get(&id).await?;
    assert_eq!(after.status, JobStatus::Cancelled);
    assert_eq!(after.error_code.as_deref(), Some("ended_by_update"));
    assert_eq!(after.staged_result, StagedResult::None);
    assert!(store.checkpoints_with_prefix(&id, "").await?.is_empty());

    // Calling reset_in again with the same error_code does not append a duplicate event.
    let mut read = db.begin_read().await?;
    let events_before: i64 = sqlx::query_scalar("SELECT count(*) FROM job_events WHERE job_id=?")
        .bind(&id)
        .fetch_one(&mut *read)
        .await.map_err(crate::persistence::PersistenceError::from)?;
    read.commit().await?;

    let mut tx = db.begin_write().await?;
    let second_prev =
        JobStore::reset_in(&mut tx, &id, Some("ended_by_update"), "Preparation reset").await?;
    tx.commit().await?;
    assert_eq!(second_prev, JobStatus::Cancelled);

    let mut read = db.begin_read().await?;
    let events_after: i64 = sqlx::query_scalar("SELECT count(*) FROM job_events WHERE job_id=?")
        .bind(&id)
        .fetch_one(&mut *read)
        .await.map_err(crate::persistence::PersistenceError::from)?;
    read.commit().await?;
    assert_eq!(events_before, events_after);
    Ok(())
}

#[tokio::test]
async fn clear_checkpoints_with_prefix_in_and_set_staged_in_update_selectively() -> Result<()> {
    let db = database().await;
    let store = JobStore::new(db.clone());
    let id = store.submit(&job("strip-op", Some("course"))).await?.id;
    let _ = store.claim(&id).await?.unwrap();
    assert!(store.put_checkpoint(&id, "l1/step", &json!(1)).await?);
    assert!(store.put_checkpoint(&id, "l2/step", &json!(2)).await?);
    assert!(
        store
            .update_staged(&id, |_| Ok(json!({"drafts": {"l1": 1, "l2": 2}})))
            .await?
    );

    let mut tx = db.begin_write().await?;
    let removed = JobStore::clear_checkpoints_with_prefix_in(&mut tx, &id, "l1/").await?;
    JobStore::set_staged_in(&mut tx, &id, Some(&json!({"drafts": {"l2": 2}}))).await?;
    tx.commit().await?;
    assert_eq!(removed, 1);

    assert_eq!(store.checkpoint(&id, "l1/step").await?, None);
    assert_eq!(store.checkpoint(&id, "l2/step").await?, Some(json!(2)));
    assert_eq!(store.staged(&id).await?, Some(json!({"drafts": {"l2": 2}})));

    let mut tx = db.begin_write().await?;
    JobStore::set_staged_in(&mut tx, &id, None).await?;
    tx.commit().await?;
    assert_eq!(store.staged(&id).await?, None);
    assert_eq!(store.get(&id).await?.staged_result, StagedResult::None);
    Ok(())
}

#[tokio::test]
async fn rank_first_in_moves_job_strictly_first_without_drifting_when_already_first() -> Result<()>
{
    let db = database().await;
    let store = JobStore::new(db.clone());
    let first = store.submit_ranked(&job("r1", Some("course")), 0).await?.id;
    let second = store.submit_ranked(&job("r2", Some("course")), 1).await?.id;
    let third = store.submit_ranked(&job("r3", Some("course")), 2).await?.id;
    let _other_subject = store
        .submit_ranked(&job("r4", Some("other")), -10)
        .await?
        .id;

    let mut tx = db.begin_write().await?;
    let promoted = JobStore::rank_first_in(&mut tx, &third).await?;
    tx.commit().await?;
    assert_eq!(promoted, -1);

    // Calling again when already strictly first keeps -1.
    let mut tx = db.begin_write().await?;
    let stayed = JobStore::rank_first_in(&mut tx, &third).await?;
    tx.commit().await?;
    assert_eq!(stayed, -1);

    let due: Vec<String> = store
        .due(KIND)
        .await?
        .into_iter()
        .filter(|j| j.subject_id.as_deref() == Some("course"))
        .map(|j| j.id)
        .collect();
    assert_eq!(due, vec![third, first, second]);
    Ok(())
}

#[tokio::test]
async fn fail_and_defer_preserve_multiline_diagnostics_past_2000_chars_up_to_64_kib_guard(
) -> Result<()> {
    let db = database().await;
    let store = JobStore::new(db);

    let stacktrace = "frame: compiler diagnostic line\n".repeat(400);
    assert!(stacktrace.chars().count() > 10_000 && stacktrace.chars().count() < ERROR_LIMIT);

    let id = store.submit(&job("diag-op", Some("course"))).await?.id;
    let _ = store.claim(&id).await?.unwrap();
    assert!(
        store
            .defer(
                &id,
                &Deferral {
                    code: "transient".into(),
                    message: stacktrace.clone(),
                    progress_message: "Retrying".into(),
                    activity: None,
                },
                Backoff {
                    initial: std::time::Duration::ZERO,
                    max: std::time::Duration::ZERO,
                },
            )
            .await?
    );
    assert_eq!(
        store.get(&id).await?.error_message.as_deref(),
        Some(stacktrace.as_str())
    );

    let _ = store.claim(&id).await?.unwrap();
    let runaway = "e".repeat(ERROR_LIMIT + 500);
    assert!(store.fail(&id, "fatal", &runaway).await?);
    assert_eq!(
        store
            .get(&id)
            .await?
            .error_message
            .as_deref()
            .map(|m| m.chars().count()),
        Some(ERROR_LIMIT)
    );
    Ok(())
}

#[tokio::test]
async fn prune_terminal_batch_removes_old_terminal_jobs_and_preserves_active_retry_chains(
) -> Result<()> {
    let pool = crate::testing::sqlite::migrated_in_memory()
        .await
        .unwrap();
    sqlx::query("PRAGMA foreign_keys = ON")
        .execute(&pool)
        .await
        .unwrap();
    let db = Database::new(pool.clone());
    let store = JobStore::new(db.clone());

    let old_done = store.submit(&job("old-done", Some("s1"))).await?.id;
    let _ = store.claim(&old_done).await?.unwrap();
    assert!(store.put_checkpoint(&old_done, "k", &json!(1)).await?);
    assert!(store.complete(&old_done, "ok", "Done").await?);

    let old_parent_with_live_retry = store.submit(&job("old-parent", Some("s2"))).await?.id;
    let _ = store.claim(&old_parent_with_live_retry).await?.unwrap();
    assert!(
        store
            .fail(&old_parent_with_live_retry, "err", "Boom")
            .await?
    );
    let live_child = store
        .retry(&old_parent_with_live_retry, "retry-op", "Retrying")
        .await?
        .id;

    let recent_done = store.submit(&job("recent-done", Some("s3"))).await?.id;
    let _ = store.claim(&recent_done).await?.unwrap();
    assert!(store.complete(&recent_done, "ok", "Done").await?);

    let mut unnamed = job("old-unnamed", Some("s4"));
    unnamed.kind = "test.repo.kept".into();
    let old_unnamed_kind = store.submit(&unnamed).await?.id;
    let _ = store.claim(&old_unnamed_kind).await?.unwrap();
    assert!(store.complete(&old_unnamed_kind, "ok", "Done").await?);

    // Backdate the three old jobs past the cutoff.
    let cutoff_ms = 1_000_000_i64;
    sqlx::query("UPDATE jobs SET finished_at = 100, created_at = 50 WHERE id IN (?, ?, ?)")
        .bind(&old_done)
        .bind(&old_parent_with_live_retry)
        .bind(&old_unnamed_kind)
        .execute(&pool)
        .await
        .unwrap();

    let deleted = store.prune_terminal_batch(&[KIND], cutoff_ms, 50).await?;
    assert_eq!(deleted, 1);
    assert!(store.get(&old_unnamed_kind).await.is_ok());

    // Old terminal job and its checkpoints/events cascaded away.
    assert!(store.get(&old_done).await.is_err());
    let old_checkpoints: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM job_checkpoints WHERE job_id = ?")
            .bind(&old_done)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(old_checkpoints, 0);

    // Parent of a still-pending retry and recent completed jobs both survive.
    assert!(store.get(&old_parent_with_live_retry).await.is_ok());
    assert!(store.get(&live_child).await.is_ok());
    assert!(store.get(&recent_done).await.is_ok());
    Ok(())
}

#[tokio::test]
async fn due_sweep_collapses_multiple_kinds_and_reports_earliest_deferred_retry() -> Result<()> {
    let db = database().await;
    let store = JobStore::new(db);

    let mut kind_b_job = job("kind-b-op", Some("s"));
    kind_b_job.kind = "test.repo.other".into();

    let id_a = store.submit(&job("kind-a-op", Some("s"))).await?.id;
    let id_b = store.submit(&kind_b_job).await?.id;
    let deferred_id = store.submit(&job("deferred-op", Some("s"))).await?.id;
    let _ = store.claim(&deferred_id).await?.unwrap();
    assert!(
        store
            .defer(
                &deferred_id,
                &Deferral {
                    code: "transient".into(),
                    message: "retry later".into(),
                    progress_message: "Waiting".into(),
                    activity: None,
                },
                Backoff {
                    initial: std::time::Duration::from_secs(60),
                    max: std::time::Duration::from_secs(60),
                },
            )
            .await?
    );

    let sweep = store
        .due_sweep(&[KIND.to_string(), "test.repo.other".to_string()])
        .await?;
    assert_eq!(sweep.due_ids.len(), 2);
    assert!(sweep.due_ids.contains(&id_a));
    assert!(sweep.due_ids.contains(&id_b));
    assert!(sweep.next_retry_not_before_ms.is_some());
    Ok(())
}
