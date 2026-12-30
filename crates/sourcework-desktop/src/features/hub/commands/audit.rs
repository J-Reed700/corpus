//! Metadata-only Audit Log browsing, streamed JSONL export, document provenance
//! lookup, and staged-blob cleanup (`plugin:hub`).

use crate::features::hub::blob_staging::{BlobStagingConfig, FsBlobStaging};
use crate::features::hub::commands::map_hub_err;
use crate::features::hub::dto::{
    HubAuditEntryDto, HubAuditPageDto, HubAuditQueryDto, HubDocumentProvenanceDto,
    HubStagingStatusDto,
};
use crate::features::hub::repository::control_store::{
    self, AuditCursor, AuditQueryFilter, HubAuditEntryRow, DEFAULT_AUDIT_PAGE_SIZE,
    MAX_AUDIT_PAGE_SIZE,
};
use sourcework_core::shared::error::{AppError, Result};
use sourcework_core::shared::persistence::Database;
use sourcework_hub::domain::AuditOutcomeClass;
use std::path::Path;
use std::str::FromStr;
use tokio::io::AsyncWriteExt;

fn audit_filter(
    query: HubAuditQueryDto,
    cursor: Option<AuditCursor>,
    page_size: u32,
) -> Result<AuditQueryFilter> {
    let outcome_class = match query.outcome_class.as_deref() {
        Some(raw) if !raw.trim().is_empty() => {
            AuditOutcomeClass::from_str(raw).map_err(AppError::InvalidInput)?
        }
        _ => AuditOutcomeClass::All,
    };
    Ok(AuditQueryFilter {
        client_id: query.client_id,
        operation: query.operation,
        outcome_class,
        cursor,
        page_size,
    })
}

fn audit_entry_dto(entry: HubAuditEntryRow) -> HubAuditEntryDto {
    HubAuditEntryDto {
        id: entry.id,
        at: entry.at,
        client_id: entry.client_id,
        client_name: entry.client_name,
        operation: entry.operation,
        outcome: entry.outcome,
        result_count: entry.result_count,
        latency_ms: entry.latency_ms,
    }
}

pub async fn hub_list_audit_entries_impl(
    db: &Database,
    query: Option<HubAuditQueryDto>,
) -> Result<HubAuditPageDto> {
    let query = query.unwrap_or_default();
    let cursor = match query
        .cursor
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => Some(AuditCursor::decode(raw).map_err(map_hub_err)?),
        None => None,
    };
    let page_size = query
        .page_size
        .unwrap_or(DEFAULT_AUDIT_PAGE_SIZE)
        .clamp(1, MAX_AUDIT_PAGE_SIZE);
    let page = control_store::list_audit_entries(db, &audit_filter(query, cursor, page_size)?)
        .await
        .map_err(map_hub_err)?;

    Ok(HubAuditPageDto {
        entries: page.entries.into_iter().map(audit_entry_dto).collect(),
        next_cursor: page.next_cursor,
    })
}

/// Writes every audit entry that matches `query` to `target` as JSON Lines, one
/// page (`MAX_AUDIT_PAGE_SIZE`) in memory at a time, and returns how many.
///
/// The entries are gathered and synced in a sibling temporary file first, then
/// atomically renamed into place so an export that fails mid-stream or on write
/// leaves any existing `target` untouched.
pub async fn hub_export_audit_jsonl_impl(
    db: &Database,
    query: Option<HubAuditQueryDto>,
    target: &Path,
) -> Result<u64> {
    let target_owned = target.to_path_buf();
    let parent = target_owned
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let io_failed = |context: &'static str| {
        move |error: std::io::Error| {
            tracing::warn!(%error, context, "Audit log export I/O failed");
            AppError::InternalError(
                "Couldn't write the audit log export file. Check the destination folder \
                 permissions and free disk space."
                    .into(),
            )
        }
    };
    let join_failed = |error: tokio::task::JoinError| {
        tracing::warn!(%error, "Audit log export worker task failed");
        AppError::InternalError("Couldn't export the audit log.".into())
    };
    let mut filter = audit_filter(query.unwrap_or_default(), None, MAX_AUDIT_PAGE_SIZE)?;
    let (gathered, std_file) = tokio::task::spawn_blocking(move || -> std::io::Result<_> {
        let temp = tempfile::NamedTempFile::new_in(&parent)?;
        let reopened = temp.reopen()?;
        Ok((temp, reopened))
    })
    .await
    .map_err(join_failed)?
    .map_err(io_failed("create_temp"))?;
    let mut file = tokio::fs::File::from_std(std_file);
    let mut exported: u64 = 0;

    loop {
        let page = control_store::list_audit_entries(db, &filter)
            .await
            .map_err(map_hub_err)?;
        let mut lines = Vec::new();
        for entry in page.entries {
            serde_json::to_writer(&mut lines, &audit_entry_dto(entry)).map_err(|error| {
                tracing::warn!(%error, "Failed to serialize audit log entry");
                AppError::InternalError("Couldn't export an audit entry.".into())
            })?;
            lines.push(b'\n');
            exported = exported.saturating_add(1);
        }
        file.write_all(&lines).await.map_err(io_failed("write"))?;
        match page.next_cursor {
            Some(next) => filter.cursor = Some(AuditCursor::decode(&next).map_err(map_hub_err)?),
            None => break,
        }
    }

    file.flush().await.map_err(io_failed("flush"))?;
    file.sync_all().await.map_err(io_failed("sync"))?;
    drop(file);

    tokio::task::spawn_blocking(move || -> std::io::Result<()> {
        match gathered.persist(&target_owned) {
            Ok(_) => Ok(()),
            Err(persist_err) if persist_err.error.kind() == std::io::ErrorKind::CrossesDevices => {
                std::fs::copy(persist_err.file.path(), &target_owned)?;
                Ok(())
            }
            Err(persist_err) => Err(persist_err.error),
        }
    })
    .await
    .map_err(join_failed)?
    .map_err(io_failed("persist"))?;
    Ok(exported)
}

pub async fn hub_get_document_provenance_impl(
    db: &Database,
    document_id: String,
) -> Result<Option<HubDocumentProvenanceDto>> {
    let trimmed = document_id.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidInput("Document ID is required".into()));
    }
    let row = control_store::get_document_provenance(db, trimmed)
        .await
        .map_err(map_hub_err)?;
    Ok(row.map(|r| HubDocumentProvenanceDto {
        document_id: r.document_id,
        instance_id: r.instance_id,
        client_id: r.client_id,
        client_name: r.client_name,
        trust: r.trust,
        observed_at: r.observed_at,
    }))
}

pub async fn hub_get_staging_status_impl(db: &Database) -> Result<HubStagingStatusDto> {
    let row = control_store::get_staging_status(db)
        .await
        .map_err(map_hub_err)?;
    Ok(HubStagingStatusDto {
        blob_count: row.blob_count,
        total_bytes: row.total_bytes,
        oldest_uploaded_at: row.oldest_uploaded_at,
    })
}

pub async fn hub_sweep_staged_blobs_impl(db: &Database, data_dir: &Path) -> Result<u32> {
    let staging = FsBlobStaging::new(db.clone(), BlobStagingConfig::for_data_dir(data_dir));
    let report = staging.sweep_expired().await.map_err(map_hub_err)?;
    let total = report.removed_blobs.saturating_add(report.removed_parts);
    Ok(u32::try_from(total).unwrap_or(u32::MAX))
}
