//! MCP tool parameter schemas (`search`, `read`, `recall`, `import`, `remember`, `revise`)
//! and `tools/list` metadata.

use std::sync::LazyLock;

use schemars::{schema_for, JsonSchema};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use sourcework_hub::AvailableOperations;

use crate::version::ProtocolVersion;

pub const TOOL_SEARCH: &str = "search";
pub const TOOL_READ: &str = "read";
pub const TOOL_RECALL: &str = "recall";
pub const TOOL_IMPORT: &str = "import";
pub const TOOL_REMEMBER: &str = "remember";
pub const TOOL_REVISE: &str = "revise";

/// Input schema for the `search` tool.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SearchParams {
    /// Natural-language or keyword search query.
    pub query: String,
    /// Optional list of vault (space) IDs to search. Omit to search all granted vaults.
    #[serde(default)]
    pub vaults: Option<Vec<String>>,
    /// Optional maximum number of passages to return (1..=50).
    #[serde(default)]
    pub limit: Option<usize>,
}

/// Input schema for the `read` tool.
///
/// Provide exactly one of `passageId` or `documentId`.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReadParams {
    /// Stable passage (chunk) ID returned by `search` or `recall` evidence.
    #[serde(default)]
    pub passage_id: Option<String>,
    /// Document ID to read sequentially.
    #[serde(default)]
    pub document_id: Option<String>,
    /// Optional keyset cursor returned by a previous `read` call.
    #[serde(default)]
    pub cursor: Option<String>,
}

/// Input schema for the `recall` tool.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecallParams {
    /// Optional text filter over remembered facts.
    #[serde(default)]
    pub query: Option<String>,
    /// Optional list of vault (space) IDs to filter. Omit for all granted scopes.
    #[serde(default)]
    pub vaults: Option<Vec<String>>,
    /// Optional list of fact kinds to filter (e.g. `constraint`, `decision`, `preference`).
    #[serde(default)]
    pub kinds: Option<Vec<String>>,
    /// Optional keyset cursor returned by a previous `recall` call.
    #[serde(default)]
    pub cursor: Option<String>,
    /// Optional maximum number of memory facts to return in this page (1..=100).
    #[serde(default)]
    pub limit: Option<usize>,
}

/// Input schema for the `import` tool (adopts a previously staged blob into the hub library).
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportArgs {
    /// 64-character lowercase SHA-256 hex digest of a blob previously uploaded via `PUT /v1/blobs/{sha256}`.
    pub sha256: String,
    /// Original filename or title. Path separators and other non-portable characters are replaced.
    pub filename: String,
    /// Optional MIME media type (e.g. `application/pdf`).
    #[serde(default)]
    pub mime_type: Option<String>,
    /// Optional destination vault (space) ID.
    #[serde(default)]
    pub vault: Option<String>,
    /// Optional display title; defaults to `filename` when omitted.
    #[serde(default)]
    pub title: Option<String>,
    /// Optional original source URL recorded on the document.
    #[serde(default)]
    pub source_url: Option<String>,
}

/// Evidence citation attached to a `remember` or `revise` proposal.
///
/// Trust is always resolved server-side from source provenance, never from caller input.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EvidenceArg {
    /// Source document ID supporting this memory proposal.
    pub document_id: String,
    /// Optional stable passage (chunk) ID within the document.
    #[serde(default)]
    pub passage_id: Option<String>,
    /// Optional short verbatim quote excerpt.
    #[serde(default)]
    pub quote: Option<String>,
}

/// Input schema for the `remember` tool (proposes a new memory fact).
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RememberArgs {
    /// Client-scoped idempotency key (max 128 UTF-8 bytes) for safe retries.
    pub operation_id: String,
    /// Natural-language statement of the proposed fact.
    pub statement: String,
    /// Fact kind (`constraint`, `goal`, `decision`, `user_fact`, `preference`, `open_question`, `established_fact`, `unresolved_change`).
    pub kind: String,
    /// Target scope (`personal` or `space`).
    pub scope: String,
    /// Destination vault (space) ID. Required when `scope` is `space`; rejected when `scope` is `personal`.
    #[serde(default)]
    pub vault: Option<String>,
    /// Optional RFC 3339 timestamp when the fact became valid.
    #[serde(default)]
    pub valid_from: Option<String>,
    /// Optional RFC 3339 timestamp when the fact ceased to apply.
    #[serde(default)]
    pub valid_until: Option<String>,
    /// Optional supporting source citations (empty evidence is always queued for owner review).
    #[serde(default)]
    pub evidence: Option<Vec<EvidenceArg>>,
}

/// Input schema for the `revise` tool (proposes correcting, forgetting, or verifying a memory fact).
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReviseArgs {
    /// Client-scoped idempotency key (max 128 UTF-8 bytes) for safe retries.
    pub operation_id: String,
    /// Identifier of the target memory fact (resolved under caller's read scope).
    pub memory_id: String,
    /// Revision action (`correct`, `forget`, or `verify`).
    pub action: String,
    /// Replacement statement. Required when `action` is `correct`; rejected for `forget` and `verify`.
    #[serde(default)]
    pub statement: Option<String>,
    /// Optional explanation shown in the owner's review queue.
    #[serde(default)]
    pub reason: Option<String>,
    /// Optional supporting source citations.
    #[serde(default)]
    pub evidence: Option<Vec<EvidenceArg>>,
}

/// Builds the JSON Schema object for a tool input parameter struct.
fn build_input_schema<T: JsonSchema>() -> Value {
    let schema = schema_for!(T);
    let mut value = serde_json::to_value(schema).unwrap_or_else(|_| json!({ "type": "object" }));
    if let Some(obj) = value.as_object_mut() {
        obj.remove("$schema");
    }
    value
}

fn read_only_annotations() -> Value {
    json!({
        "readOnlyHint": true,
        "destructiveHint": false,
        "idempotentHint": true,
        "openWorldHint": false,
    })
}

fn non_destructive_write_annotations() -> Value {
    json!({
        "readOnlyHint": false,
        "destructiveHint": false,
        "idempotentHint": true,
        "openWorldHint": false,
    })
}

fn destructive_write_annotations() -> Value {
    json!({
        "readOnlyHint": false,
        "destructiveHint": true,
        "idempotentHint": true,
        "openWorldHint": false,
    })
}

fn search_output_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "items": {
                "type": "array",
                "description": "Matching passages ranked by relevance.",
                "items": { "type": "object" }
            },
            "degraded": {
                "type": "string",
                "description": "Optional degradation code when retrieval fell back to lexical search."
            }
        },
        "required": ["items"]
    })
}

fn read_output_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "items": {
                "type": "array",
                "description": "Source text chunks for the requested passage or document.",
                "items": { "type": "object" }
            },
            "nextCursor": {
                "type": ["string", "null"],
                "description": "Keyset cursor for reading subsequent pages, or null on the final page."
            }
        },
        "required": ["items", "nextCursor"]
    })
}

fn recall_output_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "items": {
                "type": "array",
                "description": "Remembered facts matching the query within granted scopes.",
                "items": { "type": "object" }
            },
            "nextCursor": {
                "type": ["string", "null"],
                "description": "Keyset cursor for reading subsequent pages, or null on the final page."
            }
        },
        "required": ["items", "nextCursor"]
    })
}

fn import_output_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "document": {
                "type": "object",
                "description": "Reference to the adopted document."
            },
            "vault": {
                "type": ["string", "null"],
                "description": "Destination vault ID, or null when unfiled."
            },
            "alreadyExisted": { "type": "boolean" },
            "indexingQueued": { "type": "boolean" }
        },
        "required": ["document", "vault", "alreadyExisted", "indexingQueued"]
    })
}

fn proposal_output_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "disposition": {
                "type": "string",
                "enum": ["queued", "applied"]
            },
            "proposalId": { "type": "string" },
            "state": { "type": "string" },
            "alreadyExisted": { "type": "boolean" },
            "queueReason": { "type": ["string", "null"] },
            "fact": { "type": "object" }
        },
        "required": ["disposition", "queueReason"]
    })
}

struct CachedToolSpec {
    with_output_schema: Value,
    without_output_schema: Value,
}

impl CachedToolSpec {
    fn build(
        name: &'static str,
        description: &'static str,
        input_schema: Value,
        output_schema: Value,
        annotations: Value,
    ) -> Self {
        let mut base = Map::new();
        base.insert("name".to_owned(), Value::String(name.to_owned()));
        base.insert(
            "description".to_owned(),
            Value::String(description.to_owned()),
        );
        base.insert("inputSchema".to_owned(), input_schema);
        base.insert("annotations".to_owned(), annotations);

        let without_output_schema = Value::Object(base.clone());
        base.insert("outputSchema".to_owned(), output_schema);
        let with_output_schema = Value::Object(base);

        Self {
            with_output_schema,
            without_output_schema,
        }
    }

    fn for_version(&self, include_output_schema: bool) -> Value {
        if include_output_schema {
            self.with_output_schema.clone()
        } else {
            self.without_output_schema.clone()
        }
    }
}

struct ToolSchemaCache {
    search: CachedToolSpec,
    read: CachedToolSpec,
    recall: CachedToolSpec,
    import: CachedToolSpec,
    remember: CachedToolSpec,
    revise: CachedToolSpec,
}

fn cached_schemas() -> &'static ToolSchemaCache {
    // global-state: immutable JSON schemas derived once from compile-time Rust
    // parameter structs so `tools/list` never re-runs `schemars` reflection.
    static CACHE: LazyLock<ToolSchemaCache> = LazyLock::new(|| {
        ToolSchemaCache {
        search: CachedToolSpec::build(
            TOOL_SEARCH,
            "Search the granted Sourcework library vaults for relevant passages with citations.",
            build_input_schema::<SearchParams>(),
            search_output_schema(),
            read_only_annotations(),
        ),
        read: CachedToolSpec::build(
            TOOL_READ,
            "Read full source text for a passage or document within granted vaults.",
            build_input_schema::<ReadParams>(),
            read_output_schema(),
            read_only_annotations(),
        ),
        recall: CachedToolSpec::build(
            TOOL_RECALL,
            "Recall remembered facts from the Sourcework memory ledger within granted scopes.",
            build_input_schema::<RecallParams>(),
            recall_output_schema(),
            read_only_annotations(),
        ),
        import: CachedToolSpec::build(
            TOOL_IMPORT,
            "Adopt a previously staged blob (uploaded via PUT /v1/blobs/{sha256}) into the hub library.",
            build_input_schema::<ImportArgs>(),
            import_output_schema(),
            non_destructive_write_annotations(),
        ),
        remember: CachedToolSpec::build(
            TOOL_REMEMBER,
            "Propose a new memory fact for owner review (or auto-accept for trusted, evidenced space facts when enabled).",
            build_input_schema::<RememberArgs>(),
            proposal_output_schema(),
            non_destructive_write_annotations(),
        ),
        revise: CachedToolSpec::build(
            TOOL_REVISE,
            "Propose correcting, forgetting, or verifying an existing remembered fact for owner review.",
            build_input_schema::<ReviseArgs>(),
            proposal_output_schema(),
            destructive_write_annotations(),
        ),
    }
    });
    &CACHE
}

/// Returns the `tools` array for the MCP `tools/list` response for `version`:
/// includes `outputSchema` on `2025-06-18` and newer revisions alongside
/// `structuredContent`, and omits it on older revisions.
pub fn tool_definitions_for(version: ProtocolVersion, available: AvailableOperations) -> Value {
    let cache = cached_schemas();
    let include_output_schema = version.supports_output_schema();
    let mut tools = Vec::new();

    if available.search {
        tools.push(cache.search.for_version(include_output_schema));
    }
    if available.read {
        tools.push(cache.read.for_version(include_output_schema));
    }
    if available.recall {
        tools.push(cache.recall.for_version(include_output_schema));
    }
    if available.import {
        tools.push(cache.import.for_version(include_output_schema));
    }
    if available.propose {
        tools.push(cache.remember.for_version(include_output_schema));
    }
    if available.revise {
        tools.push(cache.revise.for_version(include_output_schema));
    }

    Value::Array(tools)
}

/// Returns the `tools` array for the latest MCP protocol revision (including
/// `outputSchema`).
pub fn tool_definitions(available: AvailableOperations) -> Value {
    tool_definitions_for(ProtocolVersion::LATEST, available)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schemas_are_cached_in_lazylock_and_emit_output_schema_by_version() {
        let first_ptr: *const ToolSchemaCache = cached_schemas();
        let second_ptr: *const ToolSchemaCache = cached_schemas();
        assert_eq!(first_ptr, second_ptr);

        let all = AvailableOperations {
            search: true,
            read: true,
            recall: true,
            import: true,
            propose: true,
            revise: true,
        };

        let modern = tool_definitions_for(ProtocolVersion::V2025_11_25, all);
        let tools = modern.as_array().map(Vec::as_slice).unwrap_or(&[]);
        assert_eq!(tools.len(), 6);
        for tool in tools {
            assert_eq!(
                tool.get("inputSchema")
                    .and_then(|s| s.get("type"))
                    .and_then(Value::as_str),
                Some("object")
            );
            assert_eq!(
                tool.get("outputSchema")
                    .and_then(|s| s.get("type"))
                    .and_then(Value::as_str),
                Some("object")
            );
        }

        let legacy = tool_definitions_for(ProtocolVersion::V2025_03_26, all);
        let legacy_tools = legacy.as_array().map(Vec::as_slice).unwrap_or(&[]);
        assert_eq!(legacy_tools.len(), 6);
        for tool in legacy_tools {
            assert_eq!(
                tool.get("inputSchema")
                    .and_then(|s| s.get("type"))
                    .and_then(Value::as_str),
                Some("object")
            );
            assert!(tool.get("outputSchema").is_none());
        }
    }
}
