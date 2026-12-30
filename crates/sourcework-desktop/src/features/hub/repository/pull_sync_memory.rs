//! Relational memory reconciliation for Hub → local pull sync over the
//! tombstone-capable `GET /v1/sync/memories` feed.
//!
//! Enforces eight invariants:
//! 1. **Immutable `conversation_messages`**: never runs `UPDATE conversation_messages`
//!    (which would fire `trg_conversation_memory_invalidate_au`). Statement edits
//!    append a fresh `memoryNote` message via [`memory_ledger::reactivate_memory_tx`].
//! 2. **Exact round-trip correlation**: correlates forwarded local memories
//!    strictly via `hub_forwarded_memories(operation_id)` matched against
//!    `entry.origin_operation_id` — NEVER by fuzzy or exact statement text.
//! 3. **Preserve local forgets & corrections**: an `active` hub entry never
//!    reactivates or overwrites a local item that the user locally forgot
//!    (`forgotten = 1 && tombstoned_by_hub = 0`) or superseded
//!    (`state = 'superseded'`), and unchanged remote revisions are no-ops.
//! 4. **Distinct terminal states**: `forgotten` applies
//!    [`memory_ledger::forget_memory_tx`], `resolved` applies
//!    [`memory_ledger::resolve_memory_tx`], and `superseded` applies
//!    [`memory_ledger::supersede_memory_tx`].
//! 5. **Monotonic `verified_at`**: never clears or downgrades an existing local
//!    `verified_at` timestamp on any sync run.
//! 6. **Reverse vault mapping**: resolves remote vault IDs via
//!    `spoke_store::resolve_local_space_id_tx` (`S -> V`) without recreating `V`,
//!    while storing raw `remote_scope_kind`/`remote_vault_id` for pruning.
//! 7. **Scope-revocation pruning**: after Phase 2 completes,
//!    [`reconcile_scope_revocations`] forgets `origin = 'hub'` copies that fell
//!    out of `scope_summary`, leaving locally authored `spoke_forwarded` items intact.
//! 8. **The user's own forget stays the user's**: when the Hub forgets a memory
//!    because this device asked it to, the local copy is not marked withdrawn, so
//!    it can still be restored, and a copy already restored is left alone.

use super::ledger_apply::{
    load_item_sync_snapshot_tx, normalize_validity_bounds, remember_pulled_memory_tx, NewMemory,
};
use super::pull_sync_store::{
    resolve_unique_space_name_tx, MemoryPageCounts, RemoteMemorySyncEntry,
};
use super::spoke_store;
use crate::features::hub::scope::now_utc_millis;
use crate::features::hub::spoke_client::RemoteMemorySyncScopeSummary;
use crate::infrastructure::persistence::memory_ledger::{self, ReactivateParams};
use chrono::{DateTime, SecondsFormat, Utc};
use sourcework_core::domain::knowledge_command::{KnowledgeKind, KnowledgeScope};
use sourcework_core::shared::persistence::{Database, WriteTx};
use sourcework_hub::domain::{HubError, HubResult, Sensitivity};
use sqlx::Row;
use std::collections::HashSet;
use std::str::FromStr;

/// Resets `memory_cursor` and `memories_complete` so the next memory sync
/// phase performs a full resync (used when the hub rejects the cursor).
pub async fn reset_memory_cursor(db: &Database) -> HubResult<()> {
    let now = now_utc_millis();
    let mut tx = db
        .begin_write()
        .await
        .map_err(|err| HubError::Internal(format!("failed to begin write tx: {err}")))?;
    sqlx::query(
        "UPDATE hub_pull_sync_state \
         SET memory_cursor = NULL, memories_complete = 0, updated_at = ? \
         WHERE id = 1",
    )
    .bind(&now)
    .execute(&mut *tx)
    .await
    .map_err(|err| HubError::Internal(format!("failed to reset memory sync cursor: {err}")))?;
    tx.commit().await.map_err(|err| {
        HubError::Internal(format!("failed to commit memory cursor reset: {err}"))
    })?;
    Ok(())
}

struct PulledMemoryMeta<'a> {
    hub_instance_id: &'a str,
    remote_memory_id: &'a str,
    local_memory_id: &'a str,
    last_remote_updated_at: &'a str,
    /// The Hub, not the user, forgot the local copy, so the Hub may bring it back.
    tombstoned_by_hub: bool,
    /// The Hub no longer offers this memory, whoever forgot the local copy.
    withdrawn_by_hub: bool,
    /// This device asked the Hub to forget the memory and the Hub has not
    /// answered yet. Only the Hub forgetting it, or no longer sharing it with
    /// this device, ends that.
    forget_requested_here: bool,
    origin: &'a str,
    remote_scope_kind: &'a str,
    remote_vault_id: Option<&'a str>,
}

/// Reconciles one page of tombstone-capable remote memory sync entries AND
/// advances `memory_cursor` (preserving the prior cursor when `next_or_watermark`
/// is `None`) / `memories_complete` atomically inside **one** write transaction.
pub async fn reconcile_memory_page(
    db: &Database,
    hub_instance_id: &str,
    entries: &[RemoteMemorySyncEntry],
    next_or_watermark: Option<&str>,
    memories_complete: bool,
) -> HubResult<MemoryPageCounts> {
    let now = now_utc_millis();
    let mut tx = db
        .begin_write()
        .await
        .map_err(|err| HubError::Internal(format!("failed to begin write tx: {err}")))?;

    let counts = reconcile_memory_page_tx(&mut tx, hub_instance_id, entries, &now).await?;

    let synced_i64 = i64::try_from(counts.synced).unwrap_or(i64::MAX);
    let deduped_i64 = i64::try_from(counts.deduped).unwrap_or(i64::MAX);
    sqlx::query(
        "UPDATE hub_pull_sync_state \
         SET memory_cursor = COALESCE(?, memory_cursor), memories_complete = ?, \
             memories_synced = memories_synced + ?, memories_deduped = memories_deduped + ?, \
             updated_at = ? \
         WHERE id = 1",
    )
    .bind(next_or_watermark)
    .bind(i64::from(memories_complete))
    .bind(synced_i64)
    .bind(deduped_i64)
    .bind(&now)
    .execute(&mut *tx)
    .await
    .map_err(|err| HubError::Internal(format!("failed to advance memory cursor: {err}")))?;

    tx.commit()
        .await
        .map_err(|err| HubError::Internal(format!("failed to commit memory sync page: {err}")))?;
    Ok(counts)
}

/// Forgets hub-pulled copies (`origin = 'hub' AND tombstoned_by_hub = 0`) that
/// are no longer covered by the caller's latest `scope_summary`, leaving locally
/// authored `origin = 'spoke_forwarded'` memories untouched.
pub async fn reconcile_scope_revocations(
    db: &Database,
    hub_instance_id: &str,
    scope_summary: &RemoteMemorySyncScopeSummary,
) -> HubResult<u64> {
    let now = now_utc_millis();
    let accessible: HashSet<&str> = scope_summary
        .accessible_vaults
        .iter()
        .map(String::as_str)
        .collect();

    let mut tx = db
        .begin_write()
        .await
        .map_err(|err| HubError::Internal(format!("failed to begin write tx: {err}")))?;

    let rows = sqlx::query(
        "SELECT remote_memory_id, local_memory_id, remote_scope_kind, remote_vault_id, \
                withdrawn_by_hub \
         FROM hub_pulled_memories \
         WHERE hub_instance_id = ? AND origin = 'hub' AND tombstoned_by_hub = 0",
    )
    .bind(hub_instance_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|err| HubError::Internal(format!("failed to query pulled memory scopes: {err}")))?;

    let mut pruned: u64 = 0;
    for row in rows {
        let remote_memory_id: String = row.get("remote_memory_id");
        let local_memory_id: String = row.get("local_memory_id");
        let remote_scope_kind: String = row.get("remote_scope_kind");
        let remote_vault_id: Option<String> = row.get("remote_vault_id");
        let already_withdrawn = row.get::<i64, _>("withdrawn_by_hub") != 0;

        let revoked = match remote_scope_kind.as_str() {
            "personal" => !scope_summary.include_personal_memory,
            "space" => remote_vault_id
                .as_deref()
                .is_none_or(|vault_id| !accessible.contains(vault_id)),
            _ => true,
        };
        if !revoked {
            continue;
        }

        let mut mark_tombstoned_by_hub = false;
        if let Some((conv_id, state_raw, forgotten, _, _)) =
            load_item_sync_snapshot_tx(&mut tx, &local_memory_id).await?
        {
            // Forget any non-forgotten hub copy (including `resolved` and
            // `superseded` copies) when its scope is revoked so revoked facts
            // never remain readable on disk. Never mark an already-superseded
            // (locally corrected) item as `tombstoned_by_hub = 1`, or a later
            // vault re-grant would resurrect the corrected text alongside the
            // user's correction (`forget_memory_tx` sets `state = 'resolved'`).
            if forgotten == 0 {
                memory_ledger::forget_memory_tx(
                    &mut tx,
                    &local_memory_id,
                    &[&conv_id],
                    &now,
                    "hub_pull_scope_revoked",
                    None,
                )
                .await
                .map_err(|err| HubError::Internal(err.to_string()))?;
                mark_tombstoned_by_hub = state_raw != "superseded";
                pruned = pruned.saturating_add(1);
            }
        }

        // Only mark `tombstoned_by_hub = 1` when revocation actually forgot a
        // non-superseded item. Never overwrite a user's earlier local forget or
        // correction override, or a later vault re-grant would resurrect it.
        // `withdrawn_by_hub` is set either way: it is what stops the user from
        // restoring a copy they can no longer read on the Hub.
        if mark_tombstoned_by_hub || !already_withdrawn {
            sqlx::query(
                "UPDATE hub_pulled_memories \
                 SET tombstoned_by_hub = ?, withdrawn_by_hub = 1, \
                     forget_requested_here = 0, last_synced_at = ? \
                 WHERE hub_instance_id = ? AND remote_memory_id = ?",
            )
            .bind(i64::from(mark_tombstoned_by_hub))
            .bind(&now)
            .bind(hub_instance_id)
            .bind(&remote_memory_id)
            .execute(&mut *tx)
            .await
            .map_err(|err| {
                HubError::Internal(format!("failed to mark revoked pulled memory: {err}"))
            })?;
        }
    }

    tx.commit()
        .await
        .map_err(|err| HubError::Internal(format!("failed to commit scope revocations: {err}")))?;
    Ok(pruned)
}

/// Transactional memory sync helper operating on an active [`WriteTx`].
pub async fn reconcile_memory_page_tx(
    tx: &mut WriteTx,
    hub_instance_id: &str,
    entries: &[RemoteMemorySyncEntry],
    now: &str,
) -> HubResult<MemoryPageCounts> {
    let mut counts = MemoryPageCounts::default();
    for entry in entries {
        match reconcile_entry_tx(tx, hub_instance_id, entry, now).await? {
            Applied::Nothing => {}
            Applied::Known => counts.deduped = counts.deduped.saturating_add(1),
            Applied::New => counts.synced = counts.synced.saturating_add(1),
        }
    }
    Ok(counts)
}

/// What one entry of a page came to on this device.
enum Applied {
    /// It cannot be used here, or ends a memory this device never had.
    Nothing,
    /// It is about a memory this device has.
    Known,
    /// This device has the memory now.
    New,
}

/// One entry of a page, and the sync it arrived in.
struct Remote<'a> {
    hub_instance_id: &'a str,
    entry: &'a RemoteMemorySyncEntry,
    /// The entry's scope kind, known to be `"personal"` or `"space"`.
    scope_kind: &'a str,
    now: &'a str,
}

impl<'a> Remote<'a> {
    /// The mapping to `link`'s local memory, with no flag set.
    fn mapping(&self, link: &'a Link) -> PulledMemoryMeta<'a> {
        PulledMemoryMeta {
            hub_instance_id: self.hub_instance_id,
            remote_memory_id: &self.entry.id,
            local_memory_id: &link.local_memory_id,
            last_remote_updated_at: &self.entry.updated_at,
            tombstoned_by_hub: false,
            withdrawn_by_hub: false,
            forget_requested_here: false,
            origin: link.origin(),
            remote_scope_kind: self.scope_kind,
            remote_vault_id: self.entry.vault_id.as_deref(),
        }
    }
}

/// The local memory an entry stands for, and what the last sync left on it.
struct Link {
    local_memory_id: String,
    last_remote_updated_at: Option<String>,
    tombstoned_by_hub: bool,
    withdrawn_by_hub: bool,
    forget_requested_here: bool,
    /// Written on this device and sent to the Hub, rather than pulled from it.
    forwarded: bool,
}

impl Link {
    fn new(local_memory_id: String, forwarded: bool) -> Self {
        Self {
            local_memory_id,
            last_remote_updated_at: None,
            tombstoned_by_hub: false,
            withdrawn_by_hub: false,
            forget_requested_here: false,
            forwarded,
        }
    }

    fn origin(&self) -> &'static str {
        if self.forwarded {
            SPOKE_FORWARDED
        } else {
            "hub"
        }
    }
}

const SPOKE_FORWARDED: &str = "spoke_forwarded";

async fn reconcile_entry_tx(
    tx: &mut WriteTx,
    hub_instance_id: &str,
    entry: &RemoteMemorySyncEntry,
    now: &str,
) -> HubResult<Applied> {
    let scope_kind = entry.scope_kind.as_str();
    if !matches!(scope_kind, "personal" | "space") {
        tracing::warn!(
            remote_memory_id = %entry.id,
            scope_kind,
            "Skipping remote memory sync entry with unrecognized scope_kind"
        );
        return Ok(Applied::Nothing);
    }
    let remote = Remote {
        hub_instance_id,
        entry,
        scope_kind,
        now,
    };
    let link = load_link_tx(tx, &remote).await?;

    match entry.status.as_str() {
        "forgotten" | "resolved" | "superseded" => {
            let Some(link) = link else {
                return Ok(Applied::Nothing);
            };
            end_linked_memory_tx(tx, &remote, &link).await?;
            Ok(Applied::Known)
        }
        "active" => {
            if entry.statement.trim().is_empty() {
                return Ok(Applied::Nothing);
            }
            let Some(scope) = local_scope_tx(tx, &remote).await? else {
                return Ok(Applied::Nothing);
            };
            match link {
                Some(link) => {
                    update_linked_memory_tx(tx, &remote, &link, &scope).await?;
                    Ok(Applied::Known)
                }
                None => remember_new_memory_tx(tx, &remote, &scope).await,
            }
        }
        status => {
            tracing::warn!(
                remote_memory_id = %entry.id,
                status,
                "Skipping remote memory sync entry with unrecognized status"
            );
            Ok(Applied::Nothing)
        }
    }
}

/// The memory a past sync mapped the entry to, or the one this device sent to
/// the Hub under the entry's operation id.
async fn load_link_tx(tx: &mut WriteTx, remote: &Remote<'_>) -> HubResult<Option<Link>> {
    let mapped = sqlx::query(
        "SELECT local_memory_id, last_remote_updated_at, tombstoned_by_hub, \
                withdrawn_by_hub, forget_requested_here, origin \
         FROM hub_pulled_memories \
         WHERE hub_instance_id = ? AND remote_memory_id = ?",
    )
    .bind(remote.hub_instance_id)
    .bind(&remote.entry.id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|err| HubError::Internal(format!("failed to check pulled memory ledger: {err}")))?;
    if let Some(row) = mapped {
        return Ok(Some(Link {
            local_memory_id: row.get("local_memory_id"),
            last_remote_updated_at: row.get("last_remote_updated_at"),
            tombstoned_by_hub: row.get::<i64, _>("tombstoned_by_hub") != 0,
            withdrawn_by_hub: row.get::<i64, _>("withdrawn_by_hub") != 0,
            forget_requested_here: row.get::<i64, _>("forget_requested_here") != 0,
            forwarded: row.get::<String, _>("origin") == SPOKE_FORWARDED,
        }));
    }

    let Some(operation_id) = remote.entry.origin_operation_id.as_deref() else {
        return Ok(None);
    };
    let sent: Option<String> = sqlx::query_scalar(
        "SELECT local_memory_id FROM hub_forwarded_memories WHERE operation_id = ?",
    )
    .bind(operation_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|err| HubError::Internal(format!("failed to check forwarded memory ledger: {err}")))?;
    Ok(sent.map(|local_memory_id| Link::new(local_memory_id, true)))
}

/// Where an active entry belongs on this device, creating its space if need be.
async fn local_scope_tx(
    tx: &mut WriteTx,
    remote: &Remote<'_>,
) -> HubResult<Option<KnowledgeScope>> {
    if remote.scope_kind == "personal" {
        return Ok(Some(KnowledgeScope::Personal));
    }
    let Some(vault_id) = remote.entry.vault_id.as_deref() else {
        tracing::warn!(
            remote_memory_id = %remote.entry.id,
            "Skipping remote space memory missing vault_id"
        );
        return Ok(None);
    };
    let local_space_id = spoke_store::resolve_local_space_id_tx(tx, vault_id).await?;
    ensure_memory_space_exists_tx(tx, &local_space_id, remote.now).await?;
    Ok(Some(KnowledgeScope::Space(local_space_id)))
}

/// The Hub forgot, resolved or superseded a memory this device has.
async fn end_linked_memory_tx(tx: &mut WriteTx, remote: &Remote<'_>, link: &Link) -> HubResult<()> {
    let forgotten = remote.entry.status == "forgotten";
    // The Hub's answer to this device's own request, or the same answer read
    // again. Any later one is the Hub's own doing.
    let read_before =
        link.last_remote_updated_at.as_deref() == Some(remote.entry.updated_at.as_str());
    let forgotten_for_us =
        forgotten && (link.forget_requested_here || (read_before && !link.withdrawn_by_hub));
    let meta = PulledMemoryMeta {
        tombstoned_by_hub: link.tombstoned_by_hub,
        withdrawn_by_hub: forgotten && !link.forwarded && !forgotten_for_us,
        forget_requested_here: link.forget_requested_here && !forgotten,
        ..remote.mapping(link)
    };
    apply_terminal_status_tx(tx, &remote.entry.status, meta, forgotten_for_us, remote.now).await
}

/// The Hub still has a memory this device has: take over what changed there,
/// unless the user's own decision here stands against it.
async fn update_linked_memory_tx(
    tx: &mut WriteTx,
    remote: &Remote<'_>,
    link: &Link,
    scope: &KnowledgeScope,
) -> HubResult<()> {
    let local_id = link.local_memory_id.as_str();
    let Some((conv_id, state, forgotten, label, existing_verified)) =
        load_item_sync_snapshot_tx(tx, local_id).await?
    else {
        return Err(HubError::Internal(
            "pulled memory mapping references missing local item".into(),
        ));
    };
    let active = state == "active" && forgotten == 0;
    let dates = EntryDates::of(remote.entry);
    let verified_at =
        merge_monotonic_verified_at(existing_verified.as_deref(), dates.verified_at.as_deref());

    if link.forwarded {
        // Written here, so its statement, scope and validity dates are this
        // device's. Take the remote id, for later local revisions, and a later
        // verification while the memory is still active.
        backfill_forwarded_remote_id_tx(tx, local_id, &remote.entry.id).await?;
        if active && verified_at != existing_verified.as_deref() {
            set_verified_at_tx(tx, local_id, verified_at).await?;
        }
        return upsert_pulled_mapping_tx(tx, remote.mapping(link), remote.now).await;
    }

    // Never undo a local forget or correction; only refresh the sync metadata.
    let locally_overridden = state == "superseded" || (forgotten != 0 && !link.tombstoned_by_hub);
    let unchanged_on_hub =
        active && link.last_remote_updated_at.as_deref() == Some(remote.entry.updated_at.as_str());
    if !locally_overridden && !unchanged_on_hub {
        let statement = remote.entry.statement.trim();
        // Always route updates (including metadata-only scope/validity/verified_at
        // changes) through `memory_ledger` so `conversation_memory_items.revision`,
        // `updated_at`, and `conversation_memory_state.memory_revision` advance
        // consistently without appending a duplicate `memoryNote` when `label`
        // is unchanged.
        memory_ledger::reactivate_memory_tx(
            tx,
            ReactivateParams {
                item_id: local_id,
                conv_id: &conv_id,
                new_statement: (label != statement).then_some(statement),
                scope_kind: Some(remote.scope_kind),
                scope_key: match scope {
                    KnowledgeScope::Space(space_id) => Some(space_id.as_str()),
                    _ => None,
                },
                valid_from: dates.valid_from.as_deref(),
                valid_until: dates.valid_until.as_deref(),
                verified_at,
                preserve_existing_verified_at: true,
                now: remote.now,
                operation: if active {
                    "hub_pull_update"
                } else {
                    "hub_pull_reactivate"
                },
                event_operation_id: None,
            },
        )
        .await
        .map_err(|err| HubError::Internal(err.to_string()))?;
    }

    let meta = PulledMemoryMeta {
        tombstoned_by_hub: locally_overridden && link.tombstoned_by_hub,
        forget_requested_here: link.forget_requested_here,
        ..remote.mapping(link)
    };
    upsert_pulled_mapping_tx(tx, meta, remote.now).await
}

/// The Hub has a memory this device has never seen.
async fn remember_new_memory_tx(
    tx: &mut WriteTx,
    remote: &Remote<'_>,
    scope: &KnowledgeScope,
) -> HubResult<Applied> {
    let entry = remote.entry;
    let Ok(kind) = KnowledgeKind::from_str(&entry.kind) else {
        tracing::warn!(
            remote_memory_id = %entry.id,
            kind = %entry.kind,
            "Skipping remote memory sync entry with unrecognized kind"
        );
        return Ok(Applied::Nothing);
    };
    let dates = EntryDates::of(entry);
    // Length-prefix `hub_instance_id` so pairs can never collide on
    // `conversation_memory_events(conversation_id, operation_id)`.
    let event_op_id = format!(
        "hub_pull:{}:{}:{}",
        remote.hub_instance_id.len(),
        remote.hub_instance_id,
        entry.id
    );
    let memory = NewMemory {
        text: entry.statement.trim(),
        kind,
        scope,
        valid_from: dates.valid_from.as_deref(),
        valid_until: dates.valid_until.as_deref(),
    };
    let local_id = remember_pulled_memory_tx(tx, &memory, remote.now, &event_op_id).await?;
    if dates.verified_at.is_some() {
        set_verified_at_tx(tx, &local_id, dates.verified_at.as_deref()).await?;
    }
    let link = Link::new(local_id, false);
    upsert_pulled_mapping_tx(tx, remote.mapping(&link), remote.now).await?;
    Ok(Applied::New)
}

/// An entry's dates in the form this device stores. One that cannot be read is
/// left out rather than failing the page.
struct EntryDates {
    valid_from: Option<String>,
    valid_until: Option<String>,
    verified_at: Option<String>,
}

impl EntryDates {
    fn of(entry: &RemoteMemorySyncEntry) -> Self {
        let (valid_from, valid_until) = normalize_optional_validity_bounds_lossy(
            &entry.id,
            entry.valid_from.as_deref(),
            entry.valid_until.as_deref(),
        );
        let verified_at = normalize_optional_rfc3339(entry.verified_at.as_deref(), "verified_at")
            .unwrap_or_else(|err| {
                tracing::warn!(
                    remote_memory_id = %entry.id,
                    error = %err,
                    "Degrading malformed verified_at timestamp on remote memory sync entry to None"
                );
                None
            });
        Self {
            valid_from,
            valid_until,
            verified_at,
        }
    }
}

async fn set_verified_at_tx(
    tx: &mut WriteTx,
    local_memory_id: &str,
    verified_at: Option<&str>,
) -> HubResult<()> {
    sqlx::query("UPDATE conversation_memory_attributes SET verified_at = ? WHERE item_id = ?")
        .bind(verified_at)
        .bind(local_memory_id)
        .execute(&mut **tx)
        .await
        .map_err(|err| {
            HubError::Internal(format!("failed to set verified_at on a memory: {err}"))
        })?;
    Ok(())
}

async fn apply_terminal_status_tx(
    tx: &mut WriteTx,
    status: &str,
    mut meta: PulledMemoryMeta<'_>,
    forgotten_for_us: bool,
    now: &str,
) -> HubResult<()> {
    // The Hub did what this device asked. The local copy is already forgotten,
    // or the user has restored it since; either way it is the user's to decide.
    if forgotten_for_us {
        return upsert_pulled_mapping_tx(tx, meta, now).await;
    }
    // Never let hub tombstones or other clients' `revise forget` mutations
    // forget, resolve, or supersede a locally authored `spoke_forwarded` item.
    if meta.origin == SPOKE_FORWARDED {
        backfill_forwarded_remote_id_tx(tx, meta.local_memory_id, meta.remote_memory_id).await?;
        meta.tombstoned_by_hub = false;
        return upsert_pulled_mapping_tx(tx, meta, now).await;
    }

    if let Some((conv_id, state_raw, forgotten, _, _)) =
        load_item_sync_snapshot_tx(tx, meta.local_memory_id).await?
    {
        match status {
            "forgotten" if forgotten == 0 => {
                // Apply hub forget to active, resolved, and superseded hub
                // copies alike so retracted facts never remain readable.
                // Preserve `tombstoned_by_hub = false` when the local copy was
                // already `superseded` (locally corrected), because
                // `forget_memory_tx` sets `state = 'resolved'` and marking
                // `tombstoned_by_hub = true` would let a later re-grant or
                // reactivation resurrect the corrected text.
                memory_ledger::forget_memory_tx(
                    tx,
                    meta.local_memory_id,
                    &[&conv_id],
                    now,
                    "hub_pull_forget",
                    None,
                )
                .await
                .map_err(|err| HubError::Internal(err.to_string()))?;
                meta.tombstoned_by_hub = state_raw != "superseded";
            }
            "resolved" if state_raw == "active" && forgotten == 0 => {
                memory_ledger::resolve_memory_tx(
                    tx,
                    meta.local_memory_id,
                    &[&conv_id],
                    now,
                    "hub_pull_resolve",
                    None,
                )
                .await
                .map_err(|err| HubError::Internal(err.to_string()))?;
                meta.tombstoned_by_hub = false;
            }
            "superseded" if state_raw == "active" && forgotten == 0 => {
                memory_ledger::supersede_memory_tx(
                    tx,
                    meta.local_memory_id,
                    &[&conv_id],
                    now,
                    "hub_pull_supersede",
                    None,
                )
                .await
                .map_err(|err| HubError::Internal(err.to_string()))?;
                meta.tombstoned_by_hub = false;
            }
            _ => {}
        }
    }
    // Note: if the local item was already forgotten locally (`forgotten != 0`
    // and `meta.tombstoned_by_hub == false`), preserve `false` so a later hub
    // reactivation cannot resurrect a user's local forget decision.

    upsert_pulled_mapping_tx(tx, meta, now).await
}

async fn backfill_forwarded_remote_id_tx(
    tx: &mut WriteTx,
    local_memory_id: &str,
    remote_memory_id: &str,
) -> HubResult<()> {
    sqlx::query(
        "UPDATE hub_forwarded_memories \
         SET remote_memory_id = COALESCE(remote_memory_id, ?) \
         WHERE local_memory_id = ?",
    )
    .bind(remote_memory_id)
    .bind(local_memory_id)
    .execute(&mut **tx)
    .await
    .map_err(|err| HubError::Internal(format!("failed to backfill forwarded remote id: {err}")))?;
    Ok(())
}

async fn upsert_pulled_mapping_tx(
    tx: &mut WriteTx,
    meta: PulledMemoryMeta<'_>,
    now: &str,
) -> HubResult<()> {
    sqlx::query(
        "INSERT INTO hub_pulled_memories \
            (hub_instance_id, remote_memory_id, local_memory_id, last_synced_at, \
             last_remote_updated_at, tombstoned_by_hub, withdrawn_by_hub, \
             forget_requested_here, origin, remote_scope_kind, remote_vault_id) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
         ON CONFLICT(hub_instance_id, remote_memory_id) DO UPDATE SET \
            last_synced_at = excluded.last_synced_at, \
            last_remote_updated_at = excluded.last_remote_updated_at, \
            tombstoned_by_hub = excluded.tombstoned_by_hub, \
            withdrawn_by_hub = excluded.withdrawn_by_hub, \
            forget_requested_here = excluded.forget_requested_here, \
            origin = excluded.origin, \
            remote_scope_kind = excluded.remote_scope_kind, \
            remote_vault_id = excluded.remote_vault_id",
    )
    .bind(meta.hub_instance_id)
    .bind(meta.remote_memory_id)
    .bind(meta.local_memory_id)
    .bind(now)
    .bind(meta.last_remote_updated_at)
    .bind(i64::from(meta.tombstoned_by_hub))
    .bind(i64::from(meta.withdrawn_by_hub))
    .bind(i64::from(meta.forget_requested_here))
    .bind(meta.origin)
    .bind(meta.remote_scope_kind)
    .bind(meta.remote_vault_id)
    .execute(&mut **tx)
    .await
    .map_err(|err| HubError::Internal(format!("failed to upsert pulled memory mapping: {err}")))?;
    Ok(())
}

fn merge_monotonic_verified_at<'a>(
    existing: Option<&'a str>,
    incoming: Option<&'a str>,
) -> Option<&'a str> {
    match (existing, incoming) {
        (Some(a), Some(b)) => {
            let ta = DateTime::parse_from_rfc3339(a)
                .ok()
                .map(|dt| dt.with_timezone(&Utc));
            let tb = DateTime::parse_from_rfc3339(b)
                .ok()
                .map(|dt| dt.with_timezone(&Utc));
            match (ta, tb) {
                (Some(da), Some(db)) => Some(if db > da { b } else { a }),
                _ => Some(if b > a { b } else { a }),
            }
        }
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

async fn ensure_memory_space_exists_tx(
    tx: &mut WriteTx,
    local_space_id: &str,
    now: &str,
) -> HubResult<()> {
    let exists: Option<i64> = sqlx::query_scalar("SELECT 1 FROM conversation_spaces WHERE id = ?")
        .bind(local_space_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|err| HubError::Internal(format!("failed to check local space: {err}")))?;
    if exists.is_some() {
        return Ok(());
    }
    let unique_name = resolve_unique_space_name_tx(tx, local_space_id, local_space_id).await?;
    sqlx::query(
        "INSERT INTO conversation_spaces (id, name, sensitivity, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(local_space_id)
    .bind(&unique_name)
    .bind(Sensitivity::Sensitive.as_str())
    .bind(now)
    .bind(now)
    .execute(&mut **tx)
    .await
    .map_err(|err| HubError::Internal(format!("failed to create memory space: {err}")))?;
    Ok(())
}

fn normalize_optional_validity_bounds_lossy(
    remote_memory_id: &str,
    valid_from: Option<&str>,
    valid_until: Option<&str>,
) -> (Option<String>, Option<String>) {
    match normalize_validity_bounds(valid_from, valid_until) {
        Ok(bounds) => bounds,
        Err(err) => {
            tracing::warn!(
                remote_memory_id = %remote_memory_id,
                error = %err,
                "Degrading malformed validity bounds on remote memory sync entry"
            );
            let norm_from = normalize_optional_rfc3339(valid_from, "valid_from")
                .ok()
                .flatten();
            let norm_until = normalize_optional_rfc3339(valid_until, "valid_until")
                .ok()
                .flatten();
            if let (Some(from), Some(until)) = (&norm_from, &norm_until) {
                if until <= from {
                    return (None, None);
                }
            }
            (norm_from, norm_until)
        }
    }
}

fn normalize_optional_rfc3339(raw: Option<&str>, label: &str) -> HubResult<Option<String>> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => DateTime::parse_from_rfc3339(s)
            .map(|dt| {
                Some(
                    dt.with_timezone(&Utc)
                        .to_rfc3339_opts(SecondsFormat::Millis, true),
                )
            })
            .map_err(|_| HubError::InvalidQuery(format!("{label} must be an RFC 3339 timestamp"))),
        None => Ok(None),
    }
}
