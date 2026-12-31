//! Pushing batched document operations with idempotent replay, optimistic
//! version-conflict detection, and transactional outbox publication.

use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::{
    has_version_conflict, resolve_effective_base_version, ChangeRow, ConflictRow, HeadVersionRow,
    PgSyncRepository, DELETE_HEAD_SQL,
};
use crate::error::{AppError, AppResult};
use crate::sync::repository::{DeviceRecord, PushBatchResult};
use crate::sync::types::{ConflictInfo, ConflictStatus, PushChange, SyncAction};

enum ReplayOutcome {
    Accepted(String),
    Conflict(ConflictInfo),
}

impl PgSyncRepository {
    pub(super) async fn push(
        &self,
        user_id: i64,
        device_id: Uuid,
        changes: Vec<PushChange>,
    ) -> AppResult<PushBatchResult> {
        let mut tx = self.pool.begin().await?;
        // Serialize a user's pushes before reading heads or allocating operation
        // sequences. FOR UPDATE cannot lock absent heads; this also prevents a
        // later sequence committing before an earlier push from the same user.
        // Different users remain independent. The transaction owns lock release.
        sqlx::query(
            "SELECT pg_advisory_xact_lock(hashtextextended('lattice-sync-push:' || $1::text, 0))",
        )
        .bind(user_id.to_string())
        .execute(tx.as_mut())
        .await?;
        let device = Self::get_device_tx(&mut tx, user_id, device_id).await?;

        let mut accepted_paths = Vec::new();
        let mut conflicts = Vec::new();
        let mut max_seq = Self::high_watermark_tx(&mut tx, user_id).await?;

        for change in changes {
            let effective_base_version =
                resolve_effective_base_version(&change.action, change.base_version)?;

            let inserted_seq =
                Self::insert_pending_op_tx(&mut tx, user_id, device.id, &change).await?;

            let Some(op_seq) = inserted_seq else {
                let (orig_seq, outcome) =
                    Self::replay_existing_op_tx(&mut tx, user_id, device.id, &change).await?;
                max_seq = max_seq.max(orig_seq);
                match outcome {
                    ReplayOutcome::Accepted(path) => accepted_paths.push(path),
                    ReplayOutcome::Conflict(conflict) => conflicts.push(conflict),
                }
                continue;
            };
            max_seq = max_seq.max(op_seq);

            let head = sqlx::query_as::<_, HeadVersionRow>(
                r#"
                SELECT version, deleted_at IS NOT NULL AS deleted
                FROM document_heads
                WHERE user_id = $1 AND path = $2
                FOR UPDATE
                "#,
            )
            .bind(user_id)
            .bind(&change.path)
            .fetch_optional(tx.as_mut())
            .await?;

            // A deleted document still counts its versions, but its path is free:
            // creating a document there overwrites nothing anybody can lose.
            let server_version = head.as_ref().map_or(0, |item| item.version);

            if has_version_conflict(&change.action, effective_base_version, head.as_ref()) {
                let conflict = Self::record_push_conflict_tx(
                    &mut tx,
                    user_id,
                    device.id,
                    &change,
                    op_seq,
                    server_version,
                    effective_base_version,
                )
                .await?;
                conflicts.push(conflict);
                continue;
            }

            let applied_version =
                Self::apply_head_change_tx(&mut tx, user_id, device.id, &change).await?;
            Self::commit_applied_op_tx(
                &mut tx,
                user_id,
                &device,
                &change,
                op_seq,
                applied_version,
            )
            .await?;
            accepted_paths.push(change.path);
        }

        let _ = sqlx::query(
            r#"
            UPDATE devices
            SET last_seen_at = now()
            WHERE user_id = $1 AND id = $2
            "#,
        )
        .bind(user_id)
        .bind(device.id)
        .execute(tx.as_mut())
        .await?;

        let high_watermark_seq = Self::high_watermark_tx(&mut tx, user_id)
            .await?
            .max(max_seq);

        tx.commit().await?;

        Ok(PushBatchResult {
            accepted_paths,
            conflicts,
            high_watermark_seq,
        })
    }

    async fn insert_pending_op_tx(
        tx: &mut Transaction<'_, Postgres>,
        user_id: i64,
        device_id: i64,
        change: &PushChange,
    ) -> AppResult<Option<i64>> {
        sqlx::query_scalar::<_, i64>(
            r#"
            INSERT INTO document_ops (
              user_id,
              device_id,
              client_op_id,
              action,
              path,
              title,
              content,
              content_hash,
              base_version,
              applied_version
            )
            VALUES ($1, $2, $3, $4::sync_action, $5, $6, $7, $8, $9, NULL)
            ON CONFLICT (user_id, device_id, client_op_id)
            DO NOTHING
            RETURNING seq
            "#,
        )
        .bind(user_id)
        .bind(device_id)
        .bind(change.client_op_id)
        .bind(change.action.as_db_str())
        .bind(&change.path)
        .bind(&change.title)
        .bind(&change.content)
        .bind(&change.content_hash)
        .bind(change.base_version)
        .fetch_optional(tx.as_mut())
        .await
        .map_err(Into::into)
    }

    async fn replay_existing_op_tx(
        tx: &mut Transaction<'_, Postgres>,
        user_id: i64,
        device_id: i64,
        change: &PushChange,
    ) -> AppResult<(i64, ReplayOutcome)> {
        let original = sqlx::query_as::<_, ChangeRow>(
            "SELECT seq, client_op_id, action::text AS action, path, title, content,
                    content_hash, base_version, applied_version, created_at
             FROM document_ops WHERE user_id=$1 AND device_id=$2 AND client_op_id=$3",
        )
        .bind(user_id)
        .bind(device_id)
        .bind(change.client_op_id)
        .fetch_one(tx.as_mut())
        .await?;
        if original.action != change.action.as_db_str()
            || original.path != change.path
            || original.title != change.title
            || original.content != change.content
            || original.content_hash != change.content_hash
            || original.base_version != change.base_version
        {
            return Err(AppError::Conflict(
                "client_op_id was already used with a different payload".into(),
            ));
        }
        if original.applied_version.is_some() {
            return Ok((original.seq, ReplayOutcome::Accepted(original.path)));
        }
        // A rejected operation is durable too. Replaying it must
        // return its conflict, even if the document head has moved.
        let row = sqlx::query_as::<_, ConflictRow>(
            "SELECT id, path, server_version, incoming_base_version,
                    status::text AS status, created_at, resolved_at
             FROM conflicts WHERE user_id=$1 AND server_op_seq=$2
               AND incoming_device_id=$3 AND incoming_client_op_id=$4",
        )
        .bind(user_id)
        .bind(original.seq)
        .bind(device_id)
        .bind(change.client_op_id)
        .fetch_one(tx.as_mut())
        .await?;
        Ok((
            original.seq,
            ReplayOutcome::Conflict(conflict_row_to_info(row)?),
        ))
    }

    async fn record_push_conflict_tx(
        tx: &mut Transaction<'_, Postgres>,
        user_id: i64,
        device_id: i64,
        change: &PushChange,
        op_seq: i64,
        server_version: i64,
        effective_base_version: i64,
    ) -> AppResult<ConflictInfo> {
        let conflict_row = sqlx::query_as::<_, ConflictRow>(
            r#"
            INSERT INTO conflicts (
              user_id,
              path,
              server_op_seq,
              incoming_device_id,
              incoming_client_op_id,
              server_version,
              incoming_base_version,
              status
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, 'pending')
            RETURNING
              id,
              path,
              server_version,
              incoming_base_version,
              status::text AS status,
              created_at,
              resolved_at
            "#,
        )
        .bind(user_id)
        .bind(&change.path)
        .bind(op_seq)
        .bind(device_id)
        .bind(change.client_op_id)
        .bind(server_version)
        .bind(effective_base_version)
        .fetch_one(tx.as_mut())
        .await?;
        conflict_row_to_info(conflict_row)
    }

    async fn apply_head_change_tx(
        tx: &mut Transaction<'_, Postgres>,
        user_id: i64,
        device_id: i64,
        change: &PushChange,
    ) -> AppResult<i64> {
        match change.action {
            SyncAction::Delete => sqlx::query_scalar::<_, i64>(DELETE_HEAD_SQL)
                .bind(user_id)
                .bind(&change.path)
                .bind(device_id)
                .fetch_one(tx.as_mut())
                .await
                .map_err(Into::into),
            SyncAction::Create | SyncAction::Update => sqlx::query_scalar::<_, i64>(
                r#"
                INSERT INTO document_heads (
                  user_id,
                  path,
                  title,
                  content,
                  content_hash,
                  version,
                  last_modified_device_id,
                  updated_at,
                  deleted_at,
                  deleted_by_device_id
                )
                VALUES ($1, $2, $3, $4, $5, 1, $6, now(), NULL, NULL)
                ON CONFLICT (user_id, path)
                DO UPDATE SET
                  title = EXCLUDED.title,
                  content = EXCLUDED.content,
                  content_hash = EXCLUDED.content_hash,
                  version = document_heads.version + 1,
                  last_modified_device_id = EXCLUDED.last_modified_device_id,
                  updated_at = now(),
                  deleted_at = NULL,
                  deleted_by_device_id = NULL
                RETURNING version
                "#,
            )
            .bind(user_id)
            .bind(&change.path)
            .bind(&change.title)
            .bind(&change.content)
            .bind(&change.content_hash)
            .bind(device_id)
            .fetch_one(tx.as_mut())
            .await
            .map_err(Into::into),
        }
    }

    async fn commit_applied_op_tx(
        tx: &mut Transaction<'_, Postgres>,
        user_id: i64,
        device: &DeviceRecord,
        change: &PushChange,
        op_seq: i64,
        applied_version: i64,
    ) -> AppResult<()> {
        let _ = sqlx::query(
            r#"
            UPDATE document_ops
            SET applied_version = $1
            WHERE seq = $2
            "#,
        )
        .bind(applied_version)
        .bind(op_seq)
        .execute(tx.as_mut())
        .await?;

        let _ = sqlx::query(
            r#"
            INSERT INTO outbox (topic, key, payload)
            VALUES ($1, $2, $3)
            "#,
        )
        .bind("sync.document.changed")
        .bind(format!("{user_id}:{}", change.path))
        .bind(serde_json::json!({
            "user_id": user_id,
            "device_id": device.device_uuid,
            "path": change.path,
            "seq": op_seq,
            "action": change.action.as_db_str(),
            "applied_version": applied_version
        }))
        .execute(tx.as_mut())
        .await?;

        Ok(())
    }
}

fn conflict_row_to_info(row: ConflictRow) -> AppResult<ConflictInfo> {
    Ok(ConflictInfo {
        id: row.id,
        path: row.path,
        server_version: row.server_version,
        incoming_base_version: row.incoming_base_version,
        status: ConflictStatus::from_db(&row.status)
            .ok_or_else(|| AppError::Internal("invalid conflict status in database".to_string()))?,
        created_at: row.created_at,
        resolved_at: row.resolved_at,
    })
}
