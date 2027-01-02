use std::sync::Arc;

use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::sync::crypto::{
    constant_time_eq_str, is_valid_sha256_hex, sha256_hex, validate_bearer_token,
};
use crate::sync::events::{SyncDeltaEvent, SyncEventHub};
use crate::sync::repository::{
    ChunkPutOutcome, DEFAULT_CONFLICT_PAGE_LIMIT, DeviceCredentialRegistration, PullChangesParams,
    ResolveConflictParams, StoredChunk, SyncDeviceAuthRecord, SyncRepository,
};
use crate::sync::types::{
    AckRequest, AckResponse, ConflictCursor, ConflictResolution, DeviceResponse,
    ListConflictsResponse, PullChangesRequest, PullChangesResponse, PushChangesRequest,
    PushChangesResponse, RegisterDeviceRequest, ResolveConflictRequest, RevokeDeviceResponse,
    SyncAction, SyncStatusResponse,
};

/// Single-transaction & HTTP-payload batch ceiling for `/v1/sync/push`.
///
/// Resource & lock-duration guard: all operations in one push execute inside a
/// single PostgreSQL transaction holding the per-user `pg_advisory_xact_lock`.
/// Capping each request to 1,000 changes bounds transaction duration, lock hold
/// time, and HTTP JSON payload size; clients with larger offline queues batch
/// across consecutive idempotent push requests using `client_op_id`.
const MAX_PUSH_CHANGES: usize = 1000;

/// Single-page response ceiling for `/v1/sync/pull` and `/v1/sync/conflicts`.
///
/// HTTP payload & memory guard: clients paginate forward with `since_seq` /
/// `next_seq` and `next_cursor` until caught up, so bounding each page to 1,000
/// rows keeps HTTP response payloads and DB query buffers predictable.
const MAX_PULL_PAGE_LIMIT: i64 = 1000;

/// Maximum size of a single content-addressed encrypted chunk uploaded via
/// `PUT /v1/sync/chunks/{chunk_hash}` (16 MiB).
///
/// OOM & single-row `BYTEA` memory guard: FastCDC chunks typically target
/// 16 KiB–1 MiB; bounding individual chunks to 16 MiB prevents unbounded RAM
/// allocation on HTTP upload while imposing zero cap on total document or vault
/// size (large documents split across arbitrarily many chunks).
pub const MAX_ENCRYPTED_CHUNK_BYTES: usize = 16 * 1024 * 1024;

pub struct SyncServiceImpl {
    repository: Arc<dyn SyncRepository>,
    event_hub: Arc<SyncEventHub>,
}

impl SyncServiceImpl {
    pub fn new<R: SyncRepository + 'static>(repository: Arc<R>) -> Self {
        Self::with_event_hub(repository, Arc::new(SyncEventHub::new()))
    }

    pub fn with_event_hub<R: SyncRepository + 'static>(
        repository: Arc<R>,
        event_hub: Arc<SyncEventHub>,
    ) -> Self {
        Self {
            repository,
            event_hub,
        }
    }

    pub fn event_hub(&self) -> Arc<SyncEventHub> {
        Arc::clone(&self.event_hub)
    }

    pub async fn register_device(
        &self,
        user_id: i64,
        request: RegisterDeviceRequest,
    ) -> AppResult<DeviceResponse> {
        if request.device_name.trim().is_empty() {
            return Err(AppError::Validation(
                "device_name cannot be blank".to_string(),
            ));
        }

        let public_key = match request.public_key {
            Some(key) => {
                let trimmed = key.trim();
                if trimmed.is_empty() {
                    return Err(AppError::Validation(
                        "public_key cannot be blank when provided".to_string(),
                    ));
                }
                Some(trimmed.to_string())
            }
            None => None,
        };

        let auth = match request.device_token {
            Some(token) => {
                validate_bearer_token(&token, "device_token")?;
                Some(DeviceCredentialRegistration {
                    token_hash: sha256_hex(token.as_bytes()),
                    public_key,
                })
            }
            None => {
                if public_key.is_some() {
                    return Err(AppError::Validation(
                        "device_token is required when registering a device public_key".to_string(),
                    ));
                }
                None
            }
        };

        let device = self
            .repository
            .upsert_device_with_auth(user_id, request.device_id, request.device_name, auth)
            .await?;

        Ok(DeviceResponse {
            device_id: device.device_uuid,
            device_name: device.device_name,
            last_seen_at: device.last_seen_at,
            created_at: device.created_at,
        })
    }

    /// Validates a per-device bearer token against `sync_devices`, verifying
    /// `revoked_at IS NULL` and performing a constant-time digest comparison.
    pub async fn authenticate_device_token(
        &self,
        raw_token: &str,
    ) -> AppResult<Option<SyncDeviceAuthRecord>> {
        if validate_bearer_token(raw_token, "bearer token").is_err() {
            return Ok(None);
        }
        let candidate_hash = sha256_hex(raw_token.as_bytes());
        let Some(record) = self
            .repository
            .find_active_device_by_token_hash(&candidate_hash)
            .await?
        else {
            return Ok(None);
        };
        if record.revoked_at.is_some()
            || !constant_time_eq_str(&record.token_hash, &candidate_hash)
        {
            return Ok(None);
        }
        Ok(Some(record))
    }

    pub async fn revoke_device(
        &self,
        user_id: i64,
        device_id: Uuid,
    ) -> AppResult<RevokeDeviceResponse> {
        let revoked_at = self.repository.revoke_device(user_id, device_id).await?;
        Ok(RevokeDeviceResponse {
            device_id,
            revoked_at,
        })
    }

    pub async fn push_changes(
        &self,
        user_id: i64,
        request: PushChangesRequest,
    ) -> AppResult<PushChangesResponse> {
        if request.changes.is_empty() {
            return Err(AppError::Validation(
                "push request must contain at least one change".to_string(),
            ));
        }
        if request.changes.len() > MAX_PUSH_CHANGES {
            return Err(AppError::Validation(format!(
                "push requests are limited to {MAX_PUSH_CHANGES} changes",
            )));
        }

        for change in &request.changes {
            if change.path.trim().is_empty() {
                return Err(AppError::Validation(
                    "all change paths must be non-empty".to_string(),
                ));
            }
            if matches!(change.action, SyncAction::Update | SyncAction::Delete)
                && change.base_version.is_none()
            {
                return Err(AppError::Validation(
                    "base_version is required for update and delete changes".to_string(),
                ));
            }
            if let Some(envelope) = &change.envelope {
                if matches!(change.action, SyncAction::Delete) {
                    return Err(AppError::Validation(
                        "delete changes must not carry an encrypted envelope".to_string(),
                    ));
                }
                if change.title.is_some() || change.content.is_some() {
                    return Err(AppError::Validation(
                        "encrypted changes must not include plaintext title or content".to_string(),
                    ));
                }
                envelope.validate()?;
            }
        }

        let result = self
            .repository
            .push_changes(user_id, request.device_id, request.changes)
            .await?;

        if result.newly_applied_count > 0 {
            self.event_hub.publish(SyncDeltaEvent {
                user_id,
                device_id: request.device_id,
                high_watermark_seq: result.high_watermark_seq,
                op_count: result.newly_applied_count,
                conflict_id: None,
            });
        }

        Ok(PushChangesResponse {
            accepted_paths: result.accepted_paths,
            conflicts: result.conflicts,
            high_watermark_seq: result.high_watermark_seq,
        })
    }

    pub async fn pull_changes(
        &self,
        user_id: i64,
        request: PullChangesRequest,
    ) -> AppResult<PullChangesResponse> {
        let since_seq = request.since_seq.unwrap_or(0).max(0);
        let requested_limit = request.limit.unwrap_or(200);
        let limit = requested_limit.clamp(1, MAX_PULL_PAGE_LIMIT);
        let conflict_cursor = match request.conflict_cursor {
            Some(ref raw) if !raw.is_empty() => Some(ConflictCursor::decode(raw)?),
            _ => None,
        };
        let conflict_limit = request
            .conflict_limit
            .unwrap_or(DEFAULT_CONFLICT_PAGE_LIMIT)
            .clamp(1, MAX_PULL_PAGE_LIMIT);

        let batch = self
            .repository
            .pull_changes_page(PullChangesParams {
                user_id,
                device_id: request.device_id,
                since_seq,
                limit,
                conflict_cursor,
                conflict_limit,
            })
            .await?;

        Ok(PullChangesResponse {
            changes: batch.changes,
            conflicts: batch.conflicts,
            next_seq: batch.next_seq,
            next_cursor: batch.next_cursor,
        })
    }

    pub async fn list_pending_conflicts(
        &self,
        user_id: i64,
        cursor: Option<String>,
        limit: Option<i64>,
    ) -> AppResult<ListConflictsResponse> {
        let decoded_cursor = match cursor {
            Some(ref raw) if !raw.is_empty() => Some(ConflictCursor::decode(raw)?),
            _ => None,
        };
        let bounded_limit = limit
            .unwrap_or(DEFAULT_CONFLICT_PAGE_LIMIT)
            .clamp(1, MAX_PULL_PAGE_LIMIT);

        let page = self
            .repository
            .list_pending_conflicts(user_id, decoded_cursor, bounded_limit)
            .await?;

        Ok(ListConflictsResponse {
            conflicts: page.conflicts,
            next_cursor: page.next_cursor,
        })
    }

    pub async fn ack_checkpoint(
        &self,
        user_id: i64,
        request: AckRequest,
    ) -> AppResult<AckResponse> {
        let ack_seq = request.ack_seq.max(0);
        let ack = self
            .repository
            .ack_checkpoint(user_id, request.device_id, ack_seq)
            .await?;

        Ok(AckResponse {
            device_id: request.device_id,
            last_acked_seq: ack.last_acked_seq,
        })
    }

    pub async fn resolve_conflict(
        &self,
        user_id: i64,
        request: ResolveConflictRequest,
    ) -> AppResult<()> {
        if request.conflict_id <= 0 {
            return Err(AppError::Validation(
                "conflict_id must be positive".to_string(),
            ));
        }
        if matches!(request.resolution, ConflictResolution::ResolvedMerge) {
            let has_plaintext = request
                .merged_content
                .as_ref()
                .is_some_and(|value| !value.trim().is_empty());
            let has_envelope = request.merged_envelope.is_some();
            if has_plaintext && has_envelope {
                return Err(AppError::Validation(
                    "merged_content and merged_envelope are mutually exclusive".to_string(),
                ));
            }
            if !has_plaintext && !has_envelope {
                return Err(AppError::Validation(
                    "merged_content or merged_envelope is required for resolved_merge".to_string(),
                ));
            }
            if let Some(envelope) = &request.merged_envelope {
                envelope.validate()?;
            }
        } else if request.merged_envelope.is_some() {
            return Err(AppError::Validation(
                "merged_envelope is only valid for resolved_merge".to_string(),
            ));
        }

        // Device membership is verified atomically inside the repository's
        // transaction (`get_device_tx`), avoiding a redundant pre-check round-trip.
        let committed_seq = self
            .repository
            .resolve_conflict_with_params(ResolveConflictParams {
                user_id,
                device_id: request.device_id,
                conflict_id: request.conflict_id,
                resolution: request.resolution,
                merged_content: request.merged_content,
                merged_envelope: request.merged_envelope,
                head_version: request.head_version,
            })
            .await?;

        if let Some(seq) = committed_seq {
            self.event_hub.publish(SyncDeltaEvent {
                user_id,
                device_id: request.device_id,
                high_watermark_seq: seq,
                op_count: 1,
                conflict_id: Some(request.conflict_id),
            });
        }

        Ok(())
    }

    pub async fn get_status(&self, user_id: i64, device_id: Uuid) -> AppResult<SyncStatusResponse> {
        self.repository.get_status(user_id, device_id).await
    }

    pub async fn get_high_watermark(&self, user_id: i64) -> AppResult<i64> {
        self.repository.get_high_watermark(user_id).await
    }

    pub async fn put_encrypted_chunk(
        &self,
        user_id: i64,
        chunk_hash: &str,
        ciphertext: Vec<u8>,
    ) -> AppResult<ChunkPutOutcome> {
        if !is_valid_sha256_hex(chunk_hash) {
            return Err(AppError::Validation(
                "chunk_hash must be a 64-character lowercase SHA-256 hex digest".to_string(),
            ));
        }
        if ciphertext.is_empty() {
            return Err(AppError::Validation(
                "encrypted chunk body must not be empty".to_string(),
            ));
        }
        if ciphertext.len() > MAX_ENCRYPTED_CHUNK_BYTES {
            return Err(AppError::Validation(format!(
                "encrypted chunk exceeds maximum size of {MAX_ENCRYPTED_CHUNK_BYTES} bytes",
            )));
        }
        let actual_hash = sha256_hex(&ciphertext);
        if !constant_time_eq_str(&actual_hash, chunk_hash) {
            return Err(AppError::Validation(
                "chunk_hash does not match SHA-256 digest of uploaded ciphertext".to_string(),
            ));
        }

        self.repository
            .put_encrypted_chunk(user_id, chunk_hash, ciphertext)
            .await
    }

    pub async fn get_encrypted_chunk(
        &self,
        user_id: i64,
        chunk_hash: &str,
    ) -> AppResult<StoredChunk> {
        if !is_valid_sha256_hex(chunk_hash) {
            return Err(AppError::Validation(
                "chunk_hash must be a 64-character lowercase SHA-256 hex digest".to_string(),
            ));
        }
        self.repository
            .get_encrypted_chunk(user_id, chunk_hash)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("chunk not found: {chunk_hash}")))
    }

    pub async fn head_encrypted_chunk(&self, user_id: i64, chunk_hash: &str) -> AppResult<usize> {
        if !is_valid_sha256_hex(chunk_hash) {
            return Err(AppError::Validation(
                "chunk_hash must be a 64-character lowercase SHA-256 hex digest".to_string(),
            ));
        }
        self.repository
            .head_encrypted_chunk(user_id, chunk_hash)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("chunk not found: {chunk_hash}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::repository::{
        AckResult, DeviceRecord, PendingConflictsPage, PullBatch, PushBatchResult,
    };
    use crate::sync::types::{ConflictResolution, E2eeEnvelope, PushChange, SyncAction};
    use async_trait::async_trait;
    use chrono::{DateTime, Utc};
    use std::collections::HashMap;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Repository {
        calls: Mutex<Vec<String>>,
        deny_device: bool,
        fail_push: bool,
        chunks: Mutex<HashMap<(i64, String), Vec<u8>>>,
        sync_devices: Mutex<HashMap<Uuid, SyncDeviceAuthRecord>>,
    }

    impl Repository {
        fn record(&self, call: String) {
            self.calls.lock().unwrap().push(call);
        }
    }

    #[async_trait]
    impl SyncRepository for Repository {
        async fn upsert_device_with_auth(
            &self,
            user: i64,
            device: Uuid,
            name: String,
            auth: Option<DeviceCredentialRegistration>,
        ) -> AppResult<DeviceRecord> {
            self.record(format!("register:{user}:{device}"));
            if let Some(cred) = auth {
                self.sync_devices.lock().unwrap().insert(
                    device,
                    SyncDeviceAuthRecord {
                        device_id: device,
                        user_id: user,
                        token_hash: cred.token_hash,
                        public_key: cred.public_key,
                        revoked_at: None,
                        created_at: Utc::now(),
                        last_seen_at: Utc::now(),
                    },
                );
            }
            Ok(DeviceRecord {
                id: 1,
                user_id: user,
                device_uuid: device,
                device_name: name,
                created_at: Utc::now(),
                last_seen_at: Utc::now(),
            })
        }

        async fn get_device(&self, user: i64, device: Uuid) -> AppResult<DeviceRecord> {
            self.record(format!("device:{user}:{device}"));
            if self.deny_device {
                return Err(AppError::NotFound("unregistered".into()));
            }
            Ok(DeviceRecord {
                id: 1,
                user_id: user,
                device_uuid: device,
                device_name: "device".into(),
                created_at: Utc::now(),
                last_seen_at: Utc::now(),
            })
        }

        async fn find_active_device_by_token_hash(
            &self,
            token_hash: &str,
        ) -> AppResult<Option<SyncDeviceAuthRecord>> {
            Ok(self
                .sync_devices
                .lock()
                .unwrap()
                .values()
                .find(|record| record.token_hash == token_hash && record.revoked_at.is_none())
                .cloned())
        }

        async fn revoke_device(&self, user: i64, device: Uuid) -> AppResult<DateTime<Utc>> {
            let mut map = self.sync_devices.lock().unwrap();
            let Some(record) = map.get_mut(&device) else {
                return Err(AppError::NotFound("sync device not found".into()));
            };
            if record.user_id != user {
                return Err(AppError::NotFound("sync device not found".into()));
            }
            let now = record.revoked_at.unwrap_or_else(Utc::now);
            record.revoked_at = Some(now);
            Ok(now)
        }

        async fn pull_changes_page(&self, params: PullChangesParams) -> AppResult<PullBatch> {
            let cursor_tag = params
                .conflict_cursor
                .map(|c| format!(":c{}", c.id))
                .unwrap_or_default();
            self.record(format!(
                "pull:{}:{}:{}:{}:{}{}",
                params.user_id,
                params.device_id,
                params.since_seq,
                params.limit,
                params.conflict_limit,
                cursor_tag
            ));
            Ok(PullBatch {
                changes: vec![],
                conflicts: vec![],
                next_seq: 17,
                next_cursor: None,
            })
        }

        async fn list_pending_conflicts(
            &self,
            user: i64,
            cursor: Option<ConflictCursor>,
            limit: i64,
        ) -> AppResult<PendingConflictsPage> {
            self.record(format!(
                "conflicts:{user}:{limit}:{}",
                cursor.map_or(0, |c| c.id)
            ));
            Ok(PendingConflictsPage {
                conflicts: vec![],
                next_cursor: None,
            })
        }

        async fn push_changes(
            &self,
            user: i64,
            device: Uuid,
            changes: Vec<PushChange>,
        ) -> AppResult<PushBatchResult> {
            self.record(format!("push:{user}:{device}"));
            if self.fail_push {
                return Err(AppError::Internal("write failed".into()));
            }
            let count = changes.len();
            Ok(PushBatchResult {
                accepted_paths: changes.into_iter().map(|c| c.path).collect(),
                conflicts: vec![],
                high_watermark_seq: 19,
                newly_applied_count: count,
            })
        }

        async fn ack_checkpoint(&self, user: i64, device: Uuid, seq: i64) -> AppResult<AckResult> {
            self.record(format!("ack:{user}:{device}:{seq}"));
            Ok(AckResult {
                last_acked_seq: seq,
            })
        }

        async fn resolve_conflict_with_params(
            &self,
            params: ResolveConflictParams,
        ) -> AppResult<Option<i64>> {
            if self.deny_device {
                return Err(AppError::NotFound("unregistered".into()));
            }
            let body = if params.merged_envelope.is_some() {
                "<e2ee>".to_string()
            } else {
                params.merged_content.unwrap_or_default()
            };
            self.record(format!(
                "resolve:{}:{}:{}:{body}",
                params.user_id, params.device_id, params.conflict_id
            ));
            Ok(match params.resolution {
                ConflictResolution::ResolvedRemote => None,
                ConflictResolution::ResolvedLocal | ConflictResolution::ResolvedMerge => Some(25),
            })
        }

        async fn get_status(&self, user: i64, device: Uuid) -> AppResult<SyncStatusResponse> {
            self.record(format!("status:{user}:{device}"));
            Ok(SyncStatusResponse {
                device_id: device,
                last_acked_seq: 3,
                pending_conflicts: 2,
                synced_documents: 4,
                server_high_watermark_seq: 19,
            })
        }

        async fn get_high_watermark(&self, _user: i64) -> AppResult<i64> {
            Ok(19)
        }

        async fn put_encrypted_chunk(
            &self,
            user: i64,
            chunk_hash: &str,
            ciphertext: Vec<u8>,
        ) -> AppResult<ChunkPutOutcome> {
            let byte_len = ciphertext.len();
            let mut map = self.chunks.lock().unwrap();
            let key = (user, chunk_hash.to_string());
            let created = if let std::collections::hash_map::Entry::Vacant(entry) = map.entry(key) {
                entry.insert(ciphertext);
                true
            } else {
                false
            };
            Ok(ChunkPutOutcome {
                chunk_hash: chunk_hash.to_string(),
                byte_len,
                created,
            })
        }

        async fn get_encrypted_chunk(
            &self,
            user: i64,
            chunk_hash: &str,
        ) -> AppResult<Option<StoredChunk>> {
            Ok(self
                .chunks
                .lock()
                .unwrap()
                .get(&(user, chunk_hash.to_string()))
                .cloned()
                .map(|ciphertext| {
                    let byte_len = ciphertext.len();
                    StoredChunk {
                        chunk_hash: chunk_hash.to_string(),
                        ciphertext,
                        byte_len,
                    }
                }))
        }

        async fn head_encrypted_chunk(
            &self,
            user: i64,
            chunk_hash: &str,
        ) -> AppResult<Option<usize>> {
            Ok(self
                .chunks
                .lock()
                .unwrap()
                .get(&(user, chunk_hash.to_string()))
                .map(Vec::len))
        }
    }

    fn change(path: &str) -> PushChange {
        PushChange {
            client_op_id: Uuid::now_v7(),
            action: SyncAction::Update,
            path: path.into(),
            title: None,
            content: None,
            content_hash: None,
            base_version: Some(1),
            envelope: None,
        }
    }

    fn sample_envelope() -> E2eeEnvelope {
        E2eeEnvelope {
            ciphertext: vec![0xDE, 0xAD, 0xBE, 0xEF],
            nonce: vec![0x11; 24],
            key_epoch: 1,
            aad_version: 1,
            chunk_refs: Some(vec![sha256_hex(b"delta-chunk-1")]),
        }
    }

    #[tokio::test]
    async fn push_rejects_missing_base_version_for_update_and_delete_but_allows_create() {
        let repo = Arc::new(Repository::default());
        let service = SyncServiceImpl::new(repo.clone());
        let device_id = Uuid::now_v7();

        for action in [SyncAction::Update, SyncAction::Delete] {
            let mut missing_base = change("note.md");
            missing_base.action = action;
            missing_base.base_version = None;
            assert!(matches!(
                service
                    .push_changes(
                        42,
                        PushChangesRequest {
                            device_id,
                            changes: vec![missing_base],
                        },
                    )
                    .await,
                Err(AppError::Validation(_))
            ));
        }
        assert!(repo.calls.lock().unwrap().is_empty());

        let mut create_without_base = change("fresh.md");
        create_without_base.action = SyncAction::Create;
        create_without_base.base_version = None;
        let resp = service
            .push_changes(
                42,
                PushChangesRequest {
                    device_id,
                    changes: vec![create_without_base],
                },
            )
            .await
            .unwrap();
        assert_eq!(resp.accepted_paths, vec!["fresh.md".to_string()]);
        assert_eq!(repo.calls.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn push_batches_are_bounded_before_opening_a_transaction() {
        let repo = Arc::new(Repository::default());
        let service = SyncServiceImpl::new(repo.clone());
        let device_id = Uuid::now_v7();
        let oversized = PushChangesRequest {
            device_id,
            changes: vec![change("note.md"); MAX_PUSH_CHANGES + 1],
        };
        assert!(matches!(
            service.push_changes(42, oversized).await,
            Err(AppError::Validation(_))
        ));
        assert!(repo.calls.lock().unwrap().is_empty());
        let boundary = PushChangesRequest {
            device_id,
            changes: vec![change("note.md"); MAX_PUSH_CHANGES],
        };
        assert_eq!(
            service
                .push_changes(42, boundary)
                .await
                .unwrap()
                .accepted_paths
                .len(),
            MAX_PUSH_CHANGES
        );
        assert_eq!(repo.calls.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn invalid_requests_never_reach_persistence() {
        let repo = Arc::new(Repository::default());
        let service = SyncServiceImpl::new(repo.clone());
        let device_id = Uuid::now_v7();
        assert!(matches!(
            service
                .register_device(
                    42,
                    RegisterDeviceRequest {
                        device_id,
                        device_name: " ".into(),
                        device_token: None,
                        public_key: None,
                    }
                )
                .await,
            Err(AppError::Validation(_))
        ));
        for changes in [vec![], vec![change("valid"), change(" ")]] {
            assert!(matches!(
                service
                    .push_changes(42, PushChangesRequest { device_id, changes })
                    .await,
                Err(AppError::Validation(_))
            ));
        }
        for (conflict_id, content) in [
            (0, Some("content".into())),
            (1, None),
            (1, Some(" ".into())),
        ] {
            assert!(matches!(
                service
                    .resolve_conflict(
                        42,
                        ResolveConflictRequest {
                            device_id,
                            conflict_id,
                            resolution: ConflictResolution::ResolvedMerge,
                            merged_content: content,
                            merged_envelope: None,
                            head_version: None,
                        }
                    )
                    .await,
                Err(AppError::Validation(_))
            ));
        }
        assert!(repo.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn pagination_and_ack_are_bounded_and_tenant_scoped() {
        let repo = Arc::new(Repository::default());
        let service = SyncServiceImpl::new(repo.clone());
        let device_id = Uuid::now_v7();
        for (since_seq, limit, expected_since, expected_limit) in [
            (None, None, 0, 200),
            (Some(-1), Some(0), 0, 1),
            (Some(8), Some(i64::MAX), 8, 1000),
        ] {
            let result = service
                .pull_changes(
                    42,
                    PullChangesRequest {
                        device_id,
                        since_seq,
                        limit,
                        conflict_cursor: None,
                        conflict_limit: None,
                    },
                )
                .await
                .unwrap();
            assert_eq!(result.next_seq, 17);
            assert_eq!(
                repo.calls.lock().unwrap().last().unwrap(),
                &format!("pull:42:{device_id}:{expected_since}:{expected_limit}:200")
            );
        }

        let cursor = ConflictCursor::new(
            DateTime::<Utc>::from_timestamp_micros(1_735_689_600_000_000).unwrap(),
            88,
        );
        service
            .pull_changes(
                42,
                PullChangesRequest {
                    device_id,
                    since_seq: Some(0),
                    limit: Some(50),
                    conflict_cursor: Some(cursor.encode()),
                    conflict_limit: Some(500),
                },
            )
            .await
            .unwrap();
        assert_eq!(
            repo.calls.lock().unwrap().last().unwrap(),
            &format!("pull:42:{device_id}:0:50:500:c88")
        );

        let ack = service
            .ack_checkpoint(
                42,
                AckRequest {
                    device_id,
                    ack_seq: -1,
                },
            )
            .await
            .unwrap();
        assert_eq!(ack.last_acked_seq, 0);
        assert_eq!(ack.device_id, device_id);
        assert_eq!(
            repo.calls.lock().unwrap().last().unwrap(),
            &format!("ack:42:{device_id}:0")
        );
    }

    #[tokio::test]
    async fn conflict_resolution_delegates_device_check_into_repository_transaction() {
        let device_id = Uuid::now_v7();
        for deny in [false, true] {
            let repo = Arc::new(Repository {
                deny_device: deny,
                ..Default::default()
            });
            let service = SyncServiceImpl::new(repo.clone());
            let result = service
                .resolve_conflict(
                    42,
                    ResolveConflictRequest {
                        device_id,
                        conflict_id: 1,
                        resolution: ConflictResolution::ResolvedMerge,
                        merged_content: Some("merged".into()),
                        merged_envelope: None,
                        head_version: None,
                    },
                )
                .await;
            let calls = repo.calls.lock().unwrap();
            if deny {
                assert!(matches!(result, Err(AppError::NotFound(_))));
                assert!(
                    calls.is_empty(),
                    "must not perform redundant get_device pre-check: {calls:?}"
                );
            } else {
                result.unwrap();
                assert_eq!(
                    calls.as_slice(),
                    &[format!("resolve:42:{device_id}:1:merged")]
                );
            }
        }
    }

    #[tokio::test]
    async fn e2ee_envelopes_reject_plaintext_mixing_and_emit_hub_events() {
        let repo = Arc::new(Repository::default());
        let service = SyncServiceImpl::new(repo.clone());
        let device_id = Uuid::now_v7();
        let mut rx = service.event_hub().subscribe(42);

        let mut leaky = change("opaque-id-1");
        leaky.title = Some("leaked title".into());
        leaky.envelope = Some(sample_envelope());
        assert!(matches!(
            service
                .push_changes(
                    42,
                    PushChangesRequest {
                        device_id,
                        changes: vec![leaky],
                    }
                )
                .await,
            Err(AppError::Validation(_))
        ));

        let mut encrypted = change("opaque-id-1");
        encrypted.envelope = Some(sample_envelope());
        service
            .push_changes(
                42,
                PushChangesRequest {
                    device_id,
                    changes: vec![encrypted],
                },
            )
            .await
            .unwrap();

        let pushed_event = rx.try_recv().unwrap();
        assert_eq!(pushed_event.user_id, 42);
        assert_eq!(pushed_event.high_watermark_seq, 19);
        assert_eq!(pushed_event.op_count, 1);

        service
            .resolve_conflict(
                42,
                ResolveConflictRequest {
                    device_id,
                    conflict_id: 9,
                    resolution: ConflictResolution::ResolvedMerge,
                    merged_content: None,
                    merged_envelope: Some(sample_envelope()),
                    head_version: Some(1),
                },
            )
            .await
            .unwrap();

        let resolved_event = rx.try_recv().unwrap();
        assert_eq!(resolved_event.conflict_id, Some(9));
        assert_eq!(resolved_event.high_watermark_seq, 25);
    }

    #[tokio::test]
    async fn encrypted_chunks_verify_sha256_and_isolate_tenants() {
        let repo = Arc::new(Repository::default());
        let service = SyncServiceImpl::new(repo);
        let payload = b"opaque-fastcdc-xchacha20-chunk-bytes".to_vec();
        let digest = sha256_hex(&payload);

        // Digest mismatch must fail closed.
        assert!(matches!(
            service
                .put_encrypted_chunk(42, &sha256_hex(b"other"), payload.clone())
                .await,
            Err(AppError::Validation(_))
        ));
        // Empty payload must fail closed.
        assert!(matches!(
            service
                .put_encrypted_chunk(42, &sha256_hex(b""), Vec::new())
                .await,
            Err(AppError::Validation(_))
        ));

        let first = service
            .put_encrypted_chunk(42, &digest, payload.clone())
            .await
            .unwrap();
        assert!(first.created);
        assert_eq!(first.byte_len, payload.len());

        let second = service
            .put_encrypted_chunk(42, &digest, payload.clone())
            .await
            .unwrap();
        assert!(!second.created);

        assert_eq!(
            service.head_encrypted_chunk(42, &digest).await.unwrap(),
            payload.len()
        );
        assert_eq!(
            service
                .get_encrypted_chunk(42, &digest)
                .await
                .unwrap()
                .ciphertext,
            payload
        );
        assert!(matches!(
            service.get_encrypted_chunk(99, &digest).await,
            Err(AppError::NotFound(_))
        ));
    }

    #[tokio::test]
    async fn per_device_tokens_authenticate_until_revoked() {
        let repo = Arc::new(Repository::default());
        let service = SyncServiceImpl::new(repo);
        let device_id = Uuid::now_v7();
        let token = "device-secret-token-with-sufficient-entropy-0123456789";

        service
            .register_device(
                42,
                RegisterDeviceRequest {
                    device_id,
                    device_name: "MacBook Pro".into(),
                    device_token: Some(token.into()),
                    public_key: Some("ed25519:abc123".into()),
                },
            )
            .await
            .unwrap();

        let record = service
            .authenticate_device_token(token)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(record.user_id, 42);
        assert_eq!(record.device_id, device_id);
        assert!(
            service
                .authenticate_device_token("wrong-secret-token-with-sufficient-entropy-0123456789")
                .await
                .unwrap()
                .is_none()
        );

        // Cross-tenant revocation must fail closed.
        assert!(matches!(
            service.revoke_device(99, device_id).await,
            Err(AppError::NotFound(_))
        ));

        service.revoke_device(42, device_id).await.unwrap();
        assert!(
            service
                .authenticate_device_token(token)
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn responses_and_repository_failure_are_preserved() {
        let device_id = Uuid::now_v7();
        let repo = Arc::new(Repository::default());
        let service = SyncServiceImpl::new(repo.clone());
        let device = service
            .register_device(
                42,
                RegisterDeviceRequest {
                    device_id,
                    device_name: "Laptop".into(),
                    device_token: None,
                    public_key: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(device.device_id, device_id);
        assert_eq!(device.device_name, "Laptop");
        let pushed = service
            .push_changes(
                42,
                PushChangesRequest {
                    device_id,
                    changes: vec![change("note.md")],
                },
            )
            .await
            .unwrap();
        assert_eq!(pushed.accepted_paths, vec!["note.md"]);
        assert_eq!(pushed.high_watermark_seq, 19);
        let status = service.get_status(42, device_id).await.unwrap();
        assert_eq!(status.pending_conflicts, 2);
        assert!(
            repo.calls
                .lock()
                .unwrap()
                .contains(&format!("status:42:{device_id}"))
        );
        let service = SyncServiceImpl::new(Arc::new(Repository {
            fail_push: true,
            ..Default::default()
        }));
        assert!(
            matches!(service.push_changes(42, PushChangesRequest { device_id, changes: vec![change("note.md")] }).await, Err(AppError::Internal(message)) if message == "write failed")
        );
    }
}
