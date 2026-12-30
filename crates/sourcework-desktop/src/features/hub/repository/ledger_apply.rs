//! Shared transactional writer applying typed [`KnowledgeCommand`] mutations
//! onto Sourcework's `conversation_memory_items` ledger via the canonical
//! [`crate::infrastructure::persistence::memory_ledger`] primitives.
//!
//! Used by both `accept_proposal` (atomic proposal -> ledger commit in one
//! write transaction) and `SqlMemoryWriter::apply` (auto-accepted space facts).
//! Pull sync adds the Hub's memories through [`remember_pulled_memory_tx`].
//!
//! Embedding parity: like `ConversationRepository::change_knowledge`, this
//! writer intentionally does **not** write `conversation_memory_vectors`
//! eagerly; memory semantic scoring joins `conversation_memory_vectors` lazily
//! on read when message embeddings exist (populated only by the chat
//! persistence pipeline).

use crate::features::hub::scope::parse_timestamp;
use crate::infrastructure::persistence::memory_ledger::{self, CorrectParams, RememberParams};
use chrono::Utc;
use sourcework_core::domain::knowledge_command::{KnowledgeCommand, KnowledgeKind, KnowledgeScope};
use sourcework_core::shared::constants::MAX_CHAT_MESSAGE_CHARS;
use sourcework_core::shared::error::AppError;
use sourcework_core::shared::persistence::{Database, WriteTx};
use sourcework_hub::domain::{
    ClientId, Denied, FactKind, FactScope, HubError, HubResult, InstanceId, MemoryFact, MemoryId,
    OperationId, Provenance, Trust, Validity, VaultId,
};
use sqlx::{Row, SqliteConnection};
use std::str::FromStr;

/// Space ID used to anchor `Personal`-scoped inbox notes (seeded in init schema).
const GENERAL_SPACE_ID: &str = "space_general";

pub(super) fn inbox_conversation_id(space_id: &str) -> String {
    format!("hub_inbox:{space_id}")
}

fn map_app_err(err: AppError) -> HubError {
    match err {
        AppError::NotFound(_) => HubError::NotFound,
        AppError::InvalidInput(msg) => HubError::InvalidQuery(msg),
        other => HubError::Internal(other.to_string()),
    }
}

/// A memory to add to the ledger.
pub(super) struct NewMemory<'a> {
    pub text: &'a str,
    pub kind: KnowledgeKind,
    pub scope: &'a KnowledgeScope,
    pub valid_from: Option<&'a str>,
    pub valid_until: Option<&'a str>,
}

/// Applies a Hub client's typed [`KnowledgeCommand`] against
/// `conversation_memory_items` inside the caller's active SQLite write
/// transaction. Restricted spaces, and the memories in them, are refused.
///
/// When `event_operation_id` is supplied on [`KnowledgeCommand::Remember`], the
/// call is idempotent on `(inbox_conversation_id, event_operation_id)` via
/// `conversation_memory_events`'s `UNIQUE` index so auto-apply retries never
/// duplicate memory facts.
///
/// Returns the created (or previously committed) memory item ID.
pub async fn apply_knowledge_command_tx(
    tx: &mut WriteTx,
    cmd: &KnowledgeCommand,
    now: &str,
    event_operation_id: Option<&str>,
) -> HubResult<String> {
    match cmd {
        KnowledgeCommand::Remember {
            text,
            kind,
            scope,
            valid_from,
            valid_until,
        } => {
            if let KnowledgeScope::Space(space_id) = scope {
                ensure_space_open_to_clients_tx(tx, space_id).await?;
            }
            remember_tx(
                tx,
                &NewMemory {
                    text,
                    kind: *kind,
                    scope,
                    valid_from: valid_from.as_deref(),
                    valid_until: valid_until.as_deref(),
                },
                now,
                event_operation_id,
            )
            .await
        }
        KnowledgeCommand::Correct {
            memory_id,
            text,
            valid_from,
            valid_until,
        } => {
            let trimmed = validate_statement_text(text)?;
            let (norm_from, norm_until) =
                normalize_validity_bounds(valid_from.as_deref(), valid_until.as_deref())?;
            let conv_id = load_mutable_memory_conv_tx(tx, memory_id).await?;
            memory_ledger::correct_memory_tx(
                tx,
                CorrectParams {
                    write_conv_id: &conv_id,
                    target_id: memory_id,
                    target_owner_conv_id: &conv_id,
                    text: trimmed,
                    scope_kind: None,
                    scope_key: None,
                    keep_target_scope_if_none: true,
                    valid_from: norm_from.as_deref(),
                    valid_until: norm_until.as_deref(),
                    verified_at: None,
                    now,
                    operation: "hub_correct",
                    event_operation_id,
                },
            )
            .await
            .map_err(map_app_err)
        }
        KnowledgeCommand::Forget { memory_id } => {
            let conv_id = load_mutable_memory_conv_tx(tx, memory_id).await?;
            memory_ledger::forget_memory_tx(
                tx,
                memory_id,
                &[&conv_id],
                now,
                "hub_forget",
                event_operation_id,
            )
            .await
            .map_err(map_app_err)?;
            Ok(memory_id.clone())
        }
        KnowledgeCommand::Verify { memory_id } => {
            let conv_id = load_mutable_memory_conv_tx(tx, memory_id).await?;
            memory_ledger::verify_memory_tx(
                tx,
                memory_id,
                &[&conv_id],
                now,
                "hub_verify",
                event_operation_id,
            )
            .await
            .map_err(map_app_err)?;
            Ok(memory_id.clone())
        }
        _ => Err(HubError::InvalidQuery(
            "unsupported knowledge command for hub write path".into(),
        )),
    }
}

pub(super) fn normalize_validity_bounds(
    valid_from: Option<&str>,
    valid_until: Option<&str>,
) -> HubResult<(Option<String>, Option<String>)> {
    let parse_opt =
        |raw: Option<&str>, label: &str| -> HubResult<Option<chrono::DateTime<chrono::Utc>>> {
            match raw.map(str::trim).filter(|s| !s.is_empty()) {
                Some(s) => chrono::DateTime::parse_from_rfc3339(s)
                    .map(|dt| Some(dt.with_timezone(&chrono::Utc)))
                    .map_err(|_| {
                        HubError::InvalidQuery(format!("{label} must be an RFC 3339 timestamp"))
                    }),
                None => Ok(None),
            }
        };
    let from = parse_opt(valid_from, "valid_from")?;
    let until = parse_opt(valid_until, "valid_until")?;
    if let (Some(a), Some(b)) = (from, until) {
        if a.timestamp_millis() >= b.timestamp_millis() {
            return Err(HubError::InvalidQuery(
                "valid_until must be strictly later than valid_from".into(),
            ));
        }
    }
    Ok((
        from.map(|dt| dt.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
        until.map(|dt| dt.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
    ))
}

/// Records a memory this device pulled from its Hub.
///
/// A Restricted space takes it, unlike a client's command: Restricted keeps what
/// is in the space from leaving this device, not the user's own memories from
/// arriving. A refusal would also roll back the whole page, so every later pull
/// would stop at the same memory.
pub(super) async fn remember_pulled_memory_tx(
    tx: &mut WriteTx,
    memory: &NewMemory<'_>,
    now: &str,
    event_operation_id: &str,
) -> HubResult<String> {
    remember_tx(tx, memory, now, Some(event_operation_id)).await
}

async fn remember_tx(
    tx: &mut WriteTx,
    memory: &NewMemory<'_>,
    now: &str,
    event_operation_id: Option<&str>,
) -> HubResult<String> {
    let trimmed = validate_statement_text(memory.text)?;
    let (norm_from, norm_until) = normalize_validity_bounds(memory.valid_from, memory.valid_until)?;
    let (space_id, scope_kind, scope_key) = match memory.scope {
        KnowledgeScope::Space(space_id) => (space_id.as_str(), "space", Some(space_id.as_str())),
        KnowledgeScope::Personal => (GENERAL_SPACE_ID, "personal", None),
        KnowledgeScope::Conversation
        | KnowledgeScope::Pool
        | KnowledgeScope::Folder(_)
        | KnowledgeScope::Course(_) => {
            return Err(HubError::InvalidQuery(
                "hub remember requires personal or space scope".into(),
            ));
        }
    };
    let conv_id = ensure_inbox_conversation_tx(tx, space_id, now).await?;
    memory_ledger::remember_memory_tx(
        tx,
        RememberParams {
            conv_id: &conv_id,
            text: trimmed,
            kind: memory.kind.as_str(),
            scope_kind: Some(scope_kind),
            scope_key,
            valid_from: norm_from.as_deref(),
            valid_until: norm_until.as_deref(),
            verified_at: None,
            now,
            operation: "hub_remember",
            event_operation_id,
        },
    )
    .await
    .map_err(map_app_err)
}

fn validate_statement_text(raw: &str) -> HubResult<&str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(HubError::InvalidQuery(
            "memory statement cannot be empty".into(),
        ));
    }
    // Match `knowledge.rs` physical IPC / in-memory OOM guard so long hub
    // memories (> 8 KiB) reconcile cleanly without being truncated or rejected.
    if trimmed.len() > MAX_CHAT_MESSAGE_CHARS && trimmed.chars().count() > MAX_CHAT_MESSAGE_CHARS {
        return Err(HubError::InvalidQuery(format!(
            "memory statement exceeds {MAX_CHAT_MESSAGE_CHARS} characters"
        )));
    }
    Ok(trimmed)
}

async fn load_mutable_memory_conv_tx(tx: &mut WriteTx, memory_id: &str) -> HubResult<String> {
    let row = sqlx::query(
        "SELECT i.conversation_id, \
                s_conv.sensitivity AS conv_sensitivity, \
                s_scope.sensitivity AS scope_sensitivity \
         FROM conversation_memory_items i \
         JOIN conversations c ON c.id = i.conversation_id \
         LEFT JOIN conversation_spaces s_conv ON s_conv.id = c.space_id \
         LEFT JOIN conversation_memory_attributes a ON a.item_id = i.id \
         LEFT JOIN conversation_spaces s_scope ON s_scope.id = a.scope_key \
         WHERE i.id = ? AND i.state = 'active' AND COALESCE(a.forgotten, 0) = 0",
    )
    .bind(memory_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|err| HubError::Internal(format!("failed to load target memory: {err}")))?;
    let Some(row) = row else {
        return Err(HubError::NotFound);
    };
    let conv_sens: Option<String> = row.get("conv_sensitivity");
    let scope_sens: Option<String> = row.get("scope_sensitivity");
    if conv_sens
        .as_deref()
        .is_some_and(|s| !matches!(s, "public" | "personal" | "sensitive"))
        || scope_sens
            .as_deref()
            .is_some_and(|s| !matches!(s, "public" | "personal" | "sensitive"))
    {
        return Err(HubError::Denied(Denied::NoWriteAccess));
    }
    Ok(row.get("conversation_id"))
}

async fn ensure_space_open_to_clients_tx(tx: &mut WriteTx, space_id: &str) -> HubResult<()> {
    let sensitivity: Option<String> =
        sqlx::query_scalar("SELECT sensitivity FROM conversation_spaces WHERE id = ?")
            .bind(space_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|err| HubError::Internal(format!("failed to verify space: {err}")))?;
    let Some(sensitivity) = sensitivity else {
        return Err(HubError::InvalidQuery(format!(
            "target space does not exist: {space_id}"
        )));
    };
    if !matches!(sensitivity.as_str(), "public" | "personal" | "sensitive") {
        let denied = VaultId::new(space_id.to_owned())
            .map(Denied::ForbiddenVault)
            .unwrap_or(Denied::NoWriteAccess);
        return Err(HubError::Denied(denied));
    }
    Ok(())
}

/// Ensures the hidden `hub_inbox:{space_id}` conversation and its `'ready'`
/// `conversation_memory_state` row exist inside `tx`.
pub(super) async fn ensure_inbox_conversation_tx(
    tx: &mut WriteTx,
    space_id: &str,
    now: &str,
) -> HubResult<String> {
    let conv_id = inbox_conversation_id(space_id);
    let title = format!("Memory Hub Inbox ({space_id})");
    sqlx::query(
        "INSERT OR IGNORE INTO conversations \
            (id, title, space_id, created_at, updated_at, message_count, total_tokens, is_system_ledger) \
         VALUES (?, ?, ?, ?, ?, 0, 0, 1)",
    )
    .bind(&conv_id)
    .bind(&title)
    .bind(space_id)
    .bind(now)
    .bind(now)
    .execute(&mut **tx)
    .await
    .map_err(|err| HubError::Internal(format!("failed to ensure hub inbox conversation: {err}")))?;

    sqlx::query(
        "INSERT OR IGNORE INTO conversation_memory_state \
            (conversation_id, memory_revision, validity, schema_version) \
         VALUES (?, 0, 'ready', 1)",
    )
    .bind(&conv_id)
    .execute(&mut **tx)
    .await
    .map_err(|err| HubError::Internal(format!("failed to ensure hub inbox memory state: {err}")))?;
    Ok(conv_id)
}

/// Records the originating hub client/operation for a committed `Remember`
/// item so pull-sync can correlate round-tripped facts without text matching.
pub(super) async fn record_memory_origin_tx(
    tx: &mut WriteTx,
    item_id: &str,
    client_id: &str,
    operation_id: &str,
    now: &str,
) -> HubResult<()> {
    let exists: Option<String> =
        sqlx::query_scalar("SELECT id FROM conversation_memory_items WHERE id = ?")
            .bind(item_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|err| {
                HubError::Internal(format!("failed to verify memory item for origin: {err}"))
            })?;
    if exists.is_none() {
        return Ok(());
    }
    sqlx::query(
        "INSERT OR IGNORE INTO hub_memory_origins (item_id, client_id, operation_id, created_at) \
         VALUES (?, ?, ?, ?)",
    )
    .bind(item_id)
    .bind(client_id)
    .bind(operation_id)
    .bind(now)
    .execute(&mut **tx)
    .await
    .map_err(|err| HubError::Internal(format!("failed to record hub memory origin: {err}")))?;
    Ok(())
}

/// Returns `(conversation_id, is_active, forgotten, label, verified_at)` for a
/// local item inside `tx`.
pub(super) async fn load_item_sync_snapshot_tx(
    tx: &mut WriteTx,
    item_id: &str,
) -> HubResult<Option<(String, String, i64, String, Option<String>)>> {
    let row = sqlx::query(
        "SELECT i.conversation_id, i.state, COALESCE(a.forgotten, 0) AS forgotten, \
                i.label, a.verified_at \
         FROM conversation_memory_items i \
         LEFT JOIN conversation_memory_attributes a ON a.item_id = i.id \
         WHERE i.id = ?",
    )
    .bind(item_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|err| HubError::Internal(format!("failed to read local memory snapshot: {err}")))?;
    Ok(row.map(|r| {
        (
            r.get("conversation_id"),
            r.get("state"),
            r.get("forgotten"),
            r.get("label"),
            r.get("verified_at"),
        )
    }))
}

/// Loads an already-applied memory fact by `(client_id, operation_id)` on an
/// active SQLite connection for cross-path idempotency verification.
pub(super) async fn load_applied_memory_by_operation_on(
    conn: &mut SqliteConnection,
    client_id: &ClientId,
    operation_id: &OperationId,
    fallback_instance: &InstanceId,
) -> HubResult<Option<MemoryFact>> {
    let row = sqlx::query(
        "SELECT i.id, i.kind, i.label, a.scope_kind, a.scope_key, \
                a.valid_from, a.valid_until, a.verified_at, c.space_id AS conv_space_id, \
                o.created_at AS origin_created_at \
         FROM hub_memory_origins o \
         JOIN conversation_memory_items i ON i.id = o.item_id \
         JOIN conversations c ON c.id = i.conversation_id \
         LEFT JOIN conversation_memory_attributes a ON a.item_id = i.id \
         WHERE o.client_id = ? AND o.operation_id = ?",
    )
    .bind(client_id.as_str())
    .bind(operation_id.as_str())
    .fetch_optional(&mut *conn)
    .await
    .map_err(|err| HubError::Internal(format!("failed to lookup memory origin: {err}")))?;

    let Some(row) = row else {
        return Ok(None);
    };
    let id_raw: String = row.get("id");
    let kind_raw: String = row.get("kind");
    let label: String = row.get("label");
    let scope_kind: Option<String> = row.get("scope_kind");
    let scope_key: Option<String> = row.get("scope_key");
    let valid_from: Option<String> = row.get("valid_from");
    let valid_until: Option<String> = row.get("valid_until");
    let verified_at: Option<String> = row.get("verified_at");
    let conv_space_id: String = row.get("conv_space_id");
    let origin_created_at: String = row.get("origin_created_at");

    let kind = FactKind::from_str(&kind_raw)
        .map_err(|err| HubError::Internal(format!("invalid memory kind in database: {err}")))?;
    let scope = match scope_kind.as_deref() {
        Some("personal") => FactScope::Personal,
        Some("space") => {
            let vault = scope_key.ok_or_else(|| {
                HubError::Internal("space-scoped memory origin missing scope_key".into())
            })?;
            FactScope::Space(
                VaultId::new(vault)
                    .map_err(|err| HubError::Internal(format!("invalid scope_key in db: {err}")))?,
            )
        }
        _ => FactScope::Space(
            VaultId::new(conv_space_id)
                .map_err(|err| HubError::Internal(format!("invalid space_id in db: {err}")))?,
        ),
    };
    let observed_at = parse_timestamp(&origin_created_at).unwrap_or_else(Utc::now);

    Ok(Some(MemoryFact {
        id: MemoryId::new(id_raw)
            .map_err(|err| HubError::Internal(format!("invalid memory id in db: {err}")))?,
        statement: label,
        kind,
        scope,
        validity: Validity {
            valid_from: valid_from.as_deref().and_then(parse_timestamp),
            valid_until: valid_until.as_deref().and_then(parse_timestamp),
            verified_at: verified_at.as_deref().and_then(parse_timestamp),
        },
        evidence: Vec::new(),
        provenance: Provenance {
            instance: fallback_instance.clone(),
            client: Some(client_id.clone()),
            trust: Trust::Client,
            observed_at,
        },
    }))
}

/// Looks up an already-applied memory fact by `(client_id, operation_id)` for
/// cross-path idempotency verification before auto-applying or enqueueing.
pub async fn lookup_applied_memory_by_operation(
    db: &Database,
    client_id: &ClientId,
    operation_id: &OperationId,
    fallback_instance: &InstanceId,
) -> HubResult<Option<MemoryFact>> {
    let mut read = db
        .begin_read()
        .await
        .map_err(|err| HubError::Internal(format!("failed to begin read tx: {err}")))?;
    let fact =
        load_applied_memory_by_operation_on(&mut read, client_id, operation_id, fallback_instance)
            .await?;
    read.commit()
        .await
        .map_err(|err| HubError::Internal(format!("failed to commit read tx: {err}")))?;
    Ok(fact)
}

#[cfg(test)]
mod tests {
    use super::normalize_validity_bounds;
    use sourcework_hub::domain::HubError;

    #[test]
    fn normalize_validity_bounds_rejects_sub_millisecond_pair_that_truncates_equal() {
        let err = normalize_validity_bounds(
            Some("2026-12-01T09:30:00.123100Z"),
            Some("2026-12-01T09:30:00.123900Z"),
        )
        .unwrap_err();
        assert!(matches!(err, HubError::InvalidQuery(_)));

        // Distinct millisecond values remain accepted and preserve strict ordering.
        let (from, until) = normalize_validity_bounds(
            Some("2026-12-01T09:30:00.123900Z"),
            Some("2026-12-01T09:30:00.124100Z"),
        )
        .unwrap();
        assert_eq!(from.as_deref(), Some("2026-12-01T09:30:00.123Z"));
        assert_eq!(until.as_deref(), Some("2026-12-01T09:30:00.124Z"));
    }
}
