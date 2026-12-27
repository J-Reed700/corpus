//! Resolving a conflict: the reviewed head, the document it becomes, and the
//! operation other devices pull.

use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::PgSyncRepository;
use crate::error::{AppError, AppResult};
use crate::sync::types::{ConflictResolution, SyncAction};

/// Locks the target conflict row for exclusive status transition and
/// propagation to `document_heads`, `document_ops`, and `outbox`.
const LOCK_CONFLICT_FOR_RESOLVE_SQL: &str = r#"
SELECT
  path,
  server_version,
  server_op_seq,
  incoming_device_id,
  incoming_client_op_id,
  status::text AS status
FROM conflicts
WHERE user_id = $1 AND id = $2
FOR UPDATE
"#;

/// Marks a pending conflict as resolved. Enforces `AND status = 'pending'` so
/// a conflict cannot be resolved twice or overwritten after resolution.
const RESOLVE_CONFLICT_UPDATE_SQL: &str = r#"
UPDATE conflicts
SET
  status = $1::conflict_status,
  resolution_content = $2,
  resolved_at = now()
WHERE user_id = $3 AND id = $4 AND status = 'pending'
"#;

/// Appends a new applied operation row into `document_ops` when a conflict
/// resolution (`resolved_local` or `resolved_merge`) updates `document_heads`.
/// Preserves the original rejected `document_ops` row (`applied_version IS NULL`)
/// so idempotent replay still finds the original conflict while every other
/// device pulls the resolving change in monotonic `seq` order.
const INSERT_RESOLVED_OP_SQL: &str = r#"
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
VALUES ($1, $2, $3, $4::sync_action, $5, $6, $7, $8, $9, $10)
RETURNING seq
"#;

#[derive(sqlx::FromRow)]
struct HeadSnapshotRow {
    version: i64,
    title: Option<String>,
}

#[derive(sqlx::FromRow)]
struct LockedConflictRow {
    path: String,
    server_version: Option<i64>,
    server_op_seq: Option<i64>,
    incoming_device_id: Option<i64>,
    incoming_client_op_id: Option<Uuid>,
    status: String,
}

#[derive(sqlx::FromRow)]
struct ConflictingOpPayloadRow {
    action: String,
    title: Option<String>,
    content: Option<String>,
    content_hash: Option<String>,
}

impl PgSyncRepository {
    pub(super) async fn resolve(
        &self,
        user_id: i64,
        device_id: Uuid,
        conflict_id: i64,
        resolution: ConflictResolution,
        merged_content: Option<String>,
        head_version: Option<i64>,
    ) -> AppResult<()> {
        let validated_merged = match resolution {
            ConflictResolution::ResolvedMerge => {
                let content = merged_content
                    .filter(|value| !value.trim().is_empty())
                    .ok_or_else(|| {
                        AppError::Validation(
                            "merged_content is required for resolved_merge".to_string(),
                        )
                    })?;
                Some(content)
            }
            ConflictResolution::ResolvedLocal | ConflictResolution::ResolvedRemote => None,
        };

        let mut tx = self.pool.begin().await?;
        // Serialize conflict resolution with pushes for the same user so head
        // versions and `document_ops.seq` remain strictly ordered.
        sqlx::query(
            "SELECT pg_advisory_xact_lock(hashtextextended('lattice-sync-push:' || $1::text, 0))",
        )
        .bind(user_id.to_string())
        .execute(tx.as_mut())
        .await?;

        let device = Self::get_device_tx(&mut tx, user_id, device_id).await?;

        let conflict = sqlx::query_as::<_, LockedConflictRow>(LOCK_CONFLICT_FOR_RESOLVE_SQL)
            .bind(user_id)
            .bind(conflict_id)
            .fetch_optional(tx.as_mut())
            .await?
            .ok_or_else(|| {
                AppError::NotFound(format!(
                    "conflict {conflict_id} not found for user {user_id}"
                ))
            })?;

        if conflict.status != "pending" {
            return Err(AppError::Conflict(format!(
                "conflict {conflict_id} is already resolved ({})",
                conflict.status
            )));
        }

        let updated = sqlx::query(RESOLVE_CONFLICT_UPDATE_SQL)
            .bind(resolution.as_db_str())
            .bind(validated_merged.as_deref())
            .bind(user_id)
            .bind(conflict_id)
            .execute(tx.as_mut())
            .await?;

        if updated.rows_affected() == 0 {
            return Err(AppError::Conflict(format!(
                "conflict {conflict_id} is no longer pending"
            )));
        }

        match resolution {
            ConflictResolution::ResolvedRemote => {
                // Server head already holds the authoritative remote version;
                // no head mutation, new op, or outbox event is needed.
            }
            ConflictResolution::ResolvedLocal => {
                let incoming_op = if let Some(op_seq) = conflict.server_op_seq {
                    sqlx::query_as::<_, ConflictingOpPayloadRow>(
                        r#"
                        SELECT action::text AS action, title, content, content_hash
                        FROM document_ops
                        WHERE user_id = $1 AND seq = $2
                        "#,
                    )
                    .bind(user_id)
                    .bind(op_seq)
                    .fetch_optional(tx.as_mut())
                    .await?
                } else if let (Some(incoming_device_id), Some(incoming_client_op_id)) =
                    (conflict.incoming_device_id, conflict.incoming_client_op_id)
                {
                    sqlx::query_as::<_, ConflictingOpPayloadRow>(
                        r#"
                        SELECT action::text AS action, title, content, content_hash
                        FROM document_ops
                        WHERE user_id = $1 AND device_id = $2 AND client_op_id = $3
                        "#,
                    )
                    .bind(user_id)
                    .bind(incoming_device_id)
                    .bind(incoming_client_op_id)
                    .fetch_optional(tx.as_mut())
                    .await?
                } else {
                    None
                }
                .ok_or_else(|| {
                    AppError::Conflict(format!(
                        "conflicting operation for conflict {conflict_id} is no longer available"
                    ))
                })?;

                let incoming_action =
                    SyncAction::from_db(&incoming_op.action).ok_or_else(|| {
                        AppError::Internal(format!("unknown sync action {}", incoming_op.action))
                    })?;

                let head =
                    Self::lock_reviewed_head(&mut tx, user_id, &conflict, head_version).await?;
                let prev_version = head.as_ref().map(|item| item.version).unwrap_or(0);

                let (applied_version, op_action, op_title, op_content, op_hash) =
                    match incoming_action {
                        SyncAction::Delete => {
                            let version = sqlx::query_scalar::<_, i64>(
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
                                VALUES ($1, $2, NULL, NULL, NULL, 1, $3, now(), now(), $3)
                                ON CONFLICT (user_id, path)
                                DO UPDATE SET
                                  version = document_heads.version + 1,
                                  last_modified_device_id = EXCLUDED.last_modified_device_id,
                                  updated_at = now(),
                                  deleted_at = now(),
                                  deleted_by_device_id = EXCLUDED.deleted_by_device_id
                                RETURNING version
                                "#,
                            )
                            .bind(user_id)
                            .bind(&conflict.path)
                            .bind(device.id)
                            .fetch_one(tx.as_mut())
                            .await?;
                            (version, SyncAction::Delete, None, None, None)
                        }
                        SyncAction::Create | SyncAction::Update => {
                            let version = sqlx::query_scalar::<_, i64>(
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
                            .bind(&conflict.path)
                            .bind(&incoming_op.title)
                            .bind(&incoming_op.content)
                            .bind(&incoming_op.content_hash)
                            .bind(device.id)
                            .fetch_one(tx.as_mut())
                            .await?;
                            let action = if prev_version > 0 {
                                SyncAction::Update
                            } else {
                                SyncAction::Create
                            };
                            (
                                version,
                                action,
                                incoming_op.title,
                                incoming_op.content,
                                incoming_op.content_hash,
                            )
                        }
                    };

                let op_seq = sqlx::query_scalar::<_, i64>(INSERT_RESOLVED_OP_SQL)
                    .bind(user_id)
                    .bind(device.id)
                    .bind(Uuid::new_v4())
                    .bind(op_action.as_db_str())
                    .bind(&conflict.path)
                    .bind(&op_title)
                    .bind(&op_content)
                    .bind(&op_hash)
                    .bind(prev_version)
                    .bind(applied_version)
                    .fetch_one(tx.as_mut())
                    .await?;

                let _ = sqlx::query(
                    r#"
                    INSERT INTO outbox (topic, key, payload)
                    VALUES ($1, $2, $3)
                    "#,
                )
                .bind("sync.document.changed")
                .bind(format!("{user_id}:{}", conflict.path))
                .bind(serde_json::json!({
                    "user_id": user_id,
                    "device_id": device.device_uuid,
                    "path": conflict.path,
                    "seq": op_seq,
                    "action": op_action.as_db_str(),
                    "applied_version": applied_version,
                    "conflict_id": conflict_id
                }))
                .execute(tx.as_mut())
                .await?;
            }
            ConflictResolution::ResolvedMerge => {
                let merged_text = validated_merged.ok_or_else(|| {
                    AppError::Validation(
                        "merged_content is required for resolved_merge".to_string(),
                    )
                })?;

                let head =
                    Self::lock_reviewed_head(&mut tx, user_id, &conflict, head_version).await?;
                let prev_version = head.as_ref().map(|item| item.version).unwrap_or(0);
                let mut effective_title = head.and_then(|item| item.title);
                if effective_title.is_none()
                    && let Some(op_seq) = conflict.server_op_seq
                {
                    effective_title = sqlx::query_scalar::<_, Option<String>>(
                        "SELECT title FROM document_ops WHERE user_id = $1 AND seq = $2",
                    )
                    .bind(user_id)
                    .bind(op_seq)
                    .fetch_optional(tx.as_mut())
                    .await?
                    .flatten();
                }

                let merged_hash = sqlx::query_scalar::<_, String>(
                    "SELECT encode(digest(convert_to($1, 'UTF8'), 'sha256'), 'hex')",
                )
                .bind(&merged_text)
                .fetch_one(tx.as_mut())
                .await?;

                let applied_version = sqlx::query_scalar::<_, i64>(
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
                      title = COALESCE(EXCLUDED.title, document_heads.title),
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
                .bind(&conflict.path)
                .bind(&effective_title)
                .bind(&merged_text)
                .bind(&merged_hash)
                .bind(device.id)
                .fetch_one(tx.as_mut())
                .await?;

                let op_action = if prev_version > 0 {
                    SyncAction::Update
                } else {
                    SyncAction::Create
                };

                let op_seq = sqlx::query_scalar::<_, i64>(INSERT_RESOLVED_OP_SQL)
                    .bind(user_id)
                    .bind(device.id)
                    .bind(Uuid::new_v4())
                    .bind(op_action.as_db_str())
                    .bind(&conflict.path)
                    .bind(&effective_title)
                    .bind(&merged_text)
                    .bind(&merged_hash)
                    .bind(prev_version)
                    .bind(applied_version)
                    .fetch_one(tx.as_mut())
                    .await?;

                let _ = sqlx::query(
                    r#"
                    INSERT INTO outbox (topic, key, payload)
                    VALUES ($1, $2, $3)
                    "#,
                )
                .bind("sync.document.changed")
                .bind(format!("{user_id}:{}", conflict.path))
                .bind(serde_json::json!({
                    "user_id": user_id,
                    "device_id": device.device_uuid,
                    "path": conflict.path,
                    "seq": op_seq,
                    "action": op_action.as_db_str(),
                    "applied_version": applied_version,
                    "conflict_id": conflict_id
                }))
                .execute(tx.as_mut())
                .await?;
            }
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

        tx.commit().await?;

        Ok(())
    }

    /// Locks the head a resolution is about to replace, and refuses if it is not
    /// the one the resolver saw: a document edited since would otherwise lose
    /// that edit without anybody having read it.
    ///
    /// The resolver saw `head_version` when it says so, and otherwise the
    /// version recorded with the conflict. A document without a head is at
    /// version 0, as it is for pushes.
    async fn lock_reviewed_head(
        tx: &mut Transaction<'_, Postgres>,
        user_id: i64,
        conflict: &LockedConflictRow,
        head_version: Option<i64>,
    ) -> AppResult<Option<HeadSnapshotRow>> {
        let head = sqlx::query_as::<_, HeadSnapshotRow>(
            r#"
            SELECT version, title
            FROM document_heads
            WHERE user_id = $1 AND path = $2
            FOR UPDATE
            "#,
        )
        .bind(user_id)
        .bind(&conflict.path)
        .fetch_optional(tx.as_mut())
        .await?;
        let current = head.as_ref().map_or(0, |head| head.version);
        let reviewed = head_version.or(conflict.server_version).unwrap_or(0);
        if current != reviewed {
            return Err(AppError::Conflict(format!(
                "{} is now at version {current}, not {reviewed}; pull it and resolve again with head_version {current}",
                conflict.path
            )));
        }
        Ok(head)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        INSERT_RESOLVED_OP_SQL, LOCK_CONFLICT_FOR_RESOLVE_SQL, RESOLVE_CONFLICT_UPDATE_SQL,
    };

    #[test]
    fn resolve_conflict_sql_locks_and_enforces_pending_status() {
        let lock_upper = LOCK_CONFLICT_FOR_RESOLVE_SQL.to_ascii_uppercase();
        assert!(lock_upper.contains("FOR UPDATE"));
        assert!(lock_upper.contains("USER_ID = $1 AND ID = $2"));

        let update_upper = RESOLVE_CONFLICT_UPDATE_SQL.to_ascii_uppercase();
        assert!(
            update_upper.contains("AND STATUS = 'PENDING'"),
            "resolve_conflict must enforce pending status to prevent re-resolving"
        );

        let op_upper = INSERT_RESOLVED_OP_SQL.to_ascii_uppercase();
        assert!(op_upper.contains("INSERT INTO DOCUMENT_OPS"));
        assert!(op_upper.contains("APPLIED_VERSION"));
        assert!(op_upper.contains("RETURNING SEQ"));
    }
}
