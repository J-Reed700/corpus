//! Typed parameter and audit structs for transactional memory ledger mutations.

/// Scope, temporal validity, and verification attributes for a memory item.
#[derive(Debug, Clone, Copy, Default)]
pub struct MemoryAttrs<'a> {
    pub scope_kind: Option<&'a str>,
    pub scope_key: Option<&'a str>,
    pub valid_from: Option<&'a str>,
    pub valid_until: Option<&'a str>,
    pub verified_at: Option<&'a str>,
}

/// Audit metadata attached to a transactional memory ledger mutation.
#[derive(Debug, Clone, Copy)]
pub struct MemoryAudit<'a> {
    pub touch_conv_ids: &'a [&'a str],
    pub now: &'a str,
    pub operation: &'a str,
    pub event_operation_id: Option<&'a str>,
}

/// Core fields for inserting a new memory item backed by a `memoryNote`.
pub(super) struct NewMemoryItem<'a> {
    pub(super) conv_id: &'a str,
    pub(super) kind: &'a str,
    pub(super) text: &'a str,
    pub(super) message_id: &'a str,
    pub(super) sequence: i64,
    pub(super) now: &'a str,
}

/// Parameters for creating a new memory item backed by a synthetic `memoryNote`.
pub struct RememberParams<'a> {
    pub conv_id: &'a str,
    pub text: &'a str,
    pub kind: &'a str,
    pub scope_kind: Option<&'a str>,
    pub scope_key: Option<&'a str>,
    pub valid_from: Option<&'a str>,
    pub valid_until: Option<&'a str>,
    pub verified_at: Option<&'a str>,
    pub now: &'a str,
    pub operation: &'a str,
    pub event_operation_id: Option<&'a str>,
}

/// Parameters for superseding an active memory item with corrected text.
pub struct CorrectParams<'a> {
    pub write_conv_id: &'a str,
    pub target_id: &'a str,
    pub target_owner_conv_id: &'a str,
    pub text: &'a str,
    pub scope_kind: Option<&'a str>,
    pub scope_key: Option<&'a str>,
    /// When `true`, preserve the target item's existing `scope_kind`/`scope_key`
    /// unless overridden by `scope_kind`.
    pub keep_target_scope_if_none: bool,
    pub valid_from: Option<&'a str>,
    pub valid_until: Option<&'a str>,
    pub verified_at: Option<&'a str>,
    pub now: &'a str,
    pub operation: &'a str,
    pub event_operation_id: Option<&'a str>,
}

/// Parameters for reactivating a previously forgotten or resolved memory item.
pub struct ReactivateParams<'a> {
    pub item_id: &'a str,
    pub conv_id: &'a str,
    /// If `Some` and different from the item's current `label`, appends a new
    /// `memoryNote` message and updates `label` + assertion evidence.
    pub new_statement: Option<&'a str>,
    pub scope_kind: Option<&'a str>,
    pub scope_key: Option<&'a str>,
    pub valid_from: Option<&'a str>,
    pub valid_until: Option<&'a str>,
    pub verified_at: Option<&'a str>,
    /// When `true`, keep any existing non-null `verified_at` instead of
    /// overwriting it with `None`.
    pub preserve_existing_verified_at: bool,
    pub now: &'a str,
    pub operation: &'a str,
    pub event_operation_id: Option<&'a str>,
}
