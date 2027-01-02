//! MCP Resources foundation (`resources/list`, `resources/templates/list`,
//! `resources/read`) wired strictly through [`sourcework_hub::Hub`] read ports.
//!
//! Supported URI space:
//! - `sourcework://memories` — remembered facts across caller's granted scopes
//! - `sourcework://document/{documentId}` — source text of a granted document
//! - `sourcework://passage/{passageId}` — source text of a granted passage
//! - `sourcework://vault/{vaultId}/memories` — remembered facts within one vault

use std::collections::HashSet;
use std::fmt::Write as _;

use serde::Deserialize;
use serde_json::{json, Value};
use sourcework_hub::domain::{
    Cursor, HubError, PassageId, Principal, RecallQuery, SourceRef, VaultId, VaultSelector,
};
use sourcework_hub::{AvailableOperations, Hub};
use url::Url;

use crate::jsonrpc::{INTERNAL_ERROR, INVALID_PARAMS};

/// Standard MCP JSON-RPC error code when a requested resource URI is not found.
pub const RESOURCE_NOT_FOUND: i64 = -32002;

/// Physical/protocol response-size budget for paginated `resources/read` and
/// `prompts/get` text payloads (512 KiB).
///
/// Leaves JSON-escaping and JSON-RPC envelope headroom below
/// [`crate::MAX_JSONRPC_BODY_BYTES`] (1 MiB) and protects LLM host context
/// windows from unbounded single-response memory spikes. When additional pages
/// remain beyond this budget, an explicit continuation notice carrying
/// `nextCursor` is appended so truncation is never silent.
pub const MAX_RESOURCE_TEXT_BYTES: usize = 512 * 1024;

pub const URI_MEMORIES: &str = "sourcework://memories";
pub const TEMPLATE_DOCUMENT: &str = "sourcework://document/{documentId}";
pub const TEMPLATE_PASSAGE: &str = "sourcework://passage/{passageId}";
pub const TEMPLATE_VAULT_MEMORIES: &str = "sourcework://vault/{vaultId}/memories";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReadResourceParams {
    uri: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ResourceTarget {
    Memories,
    Document(String),
    Passage(PassageId),
    VaultMemories(VaultId),
}

/// Static resources advertised by `resources/list` for `available` operations.
pub fn list_resources(available: AvailableOperations) -> Value {
    let mut resources = Vec::new();
    if available.recall {
        resources.push(json!({
            "uri": URI_MEMORIES,
            "name": "memories",
            "title": "Sourcework Memory Ledger",
            "description": "Remembered facts across the caller's granted Sourcework scopes.",
            "mimeType": "text/plain",
        }));
    }
    json!({ "resources": resources })
}

/// URI templates advertised by `resources/templates/list` for `available` operations.
pub fn list_resource_templates(available: AvailableOperations) -> Value {
    let mut templates = Vec::new();
    if available.read {
        templates.push(json!({
            "uriTemplate": TEMPLATE_DOCUMENT,
            "name": "document",
            "title": "Sourcework Document",
            "description": "Read full source text of a granted document by ID.",
            "mimeType": "text/plain",
        }));
        templates.push(json!({
            "uriTemplate": TEMPLATE_PASSAGE,
            "name": "passage",
            "title": "Sourcework Passage",
            "description": "Read full source text of a granted passage by ID.",
            "mimeType": "text/plain",
        }));
    }
    if available.recall {
        templates.push(json!({
            "uriTemplate": TEMPLATE_VAULT_MEMORIES,
            "name": "vault-memories",
            "title": "Sourcework Vault Memories",
            "description": "Read remembered facts scoped to a single granted vault.",
            "mimeType": "text/plain",
        }));
    }
    json!({ "resourceTemplates": templates })
}

/// Parse and strictly validate a canonical `sourcework://` resource URI.
pub fn parse_resource_uri(raw: &str) -> Result<ResourceTarget, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("resource uri must not be empty".to_owned());
    }
    let parsed = Url::parse(trimmed).map_err(|err| format!("invalid resource uri: {err}"))?;
    if parsed.scheme() != "sourcework" {
        return Err(format!(
            "unsupported resource uri scheme '{}'; expected 'sourcework'",
            parsed.scheme()
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("resource uri must not contain userinfo".to_owned());
    }
    if parsed.query().is_some() || parsed.fragment().is_some() || parsed.port().is_some() {
        return Err("resource uri must not contain port, query, or fragment".to_owned());
    }

    // Reject unnormalized dot-segments, empty segments, or trailing slashes in
    // the raw URI before `Url::parse` collapses `/.` or `/..` segments.
    if let Some((_, after_scheme)) = trimmed.split_once("://") {
        if let Some((_, raw_path)) = after_scheme.split_once('/') {
            if raw_path.is_empty() {
                return Err("resource uri must not have a trailing slash".to_owned());
            }
            if raw_path
                .split('/')
                .any(|seg| seg.is_empty() || seg == "." || seg == "..")
            {
                return Err("resource uri must not contain empty or dot path segments".to_owned());
            }
        }
    }

    let Some(host) = parsed.host_str() else {
        return Err("resource uri is missing resource kind".to_owned());
    };
    let path = parsed.path();
    if path.ends_with('/') {
        return Err("resource uri must not have a trailing slash".to_owned());
    }

    let segments: Vec<&str> = if path.is_empty() {
        Vec::new()
    } else {
        let Some(rest) = path.strip_prefix('/') else {
            return Err("invalid resource uri path".to_owned());
        };
        let parts: Vec<&str> = rest.split('/').collect();
        if parts.iter().any(|seg| seg.is_empty()) {
            return Err("resource uri must not contain empty path segments".to_owned());
        }
        parts
    };

    match (host, segments.as_slice()) {
        ("memories", []) => Ok(ResourceTarget::Memories),
        ("document", [raw_id]) => {
            let id = decode_segment(raw_id)?;
            Ok(ResourceTarget::Document(id))
        }
        ("passage", [raw_id]) => {
            let id = decode_segment(raw_id)?;
            let pid = PassageId::new(id).map_err(|err| err.to_string())?;
            Ok(ResourceTarget::Passage(pid))
        }
        ("vault", [raw_vault, "memories"]) => {
            let id = decode_segment(raw_vault)?;
            let vault = VaultId::new(id).map_err(|err| err.to_string())?;
            Ok(ResourceTarget::VaultMemories(vault))
        }
        _ => Err(format!("unrecognized sourcework resource uri: {trimmed}")),
    }
}

fn decode_segment(raw: &str) -> Result<String, String> {
    let decoded = percent_decode(raw)?;
    if decoded.is_empty()
        || decoded.trim() != decoded
        || decoded == "."
        || decoded == ".."
        || decoded.contains('/')
        || decoded.contains('\\')
        || decoded.contains('\0')
    {
        return Err("invalid resource identifier segment".to_owned());
    }
    Ok(decoded)
}

fn percent_decode(input: &str) -> Result<String, String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut idx = 0usize;
    while idx < bytes.len() {
        let Some(&b) = bytes.get(idx) else {
            break;
        };
        if b == b'%' {
            let Some(&hi) = bytes.get(idx + 1) else {
                return Err("truncated percent-encoding in resource uri".to_owned());
            };
            let Some(&lo) = bytes.get(idx + 2) else {
                return Err("truncated percent-encoding in resource uri".to_owned());
            };
            let Some(val) = decode_hex_pair(hi, lo) else {
                return Err("invalid percent-encoding in resource uri".to_owned());
            };
            out.push(val);
            idx += 3;
        } else {
            out.push(b);
            idx += 1;
        }
    }
    String::from_utf8(out).map_err(|_| "resource uri segment is not valid UTF-8".to_owned())
}

const fn decode_hex_pair(hi: u8, lo: u8) -> Option<u8> {
    let Some(h) = decode_hex_nibble(hi) else {
        return None;
    };
    let Some(l) = decode_hex_nibble(lo) else {
        return None;
    };
    Some((h << 4) | l)
}

const fn decode_hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Handle an MCP `resources/read` JSON-RPC request.
pub async fn read_resource(
    hub: &Hub,
    principal: &Principal,
    params: Option<Value>,
) -> Result<Value, (i64, String)> {
    let Some(raw_params) = params else {
        return Err((INVALID_PARAMS, "missing resources/read params".to_owned()));
    };
    let parsed: ReadResourceParams = serde_json::from_value(raw_params).map_err(|err| {
        (
            INVALID_PARAMS,
            format!("invalid resources/read params: {err}"),
        )
    })?;

    let canonical_uri = parsed.uri.trim();
    let target = parse_resource_uri(canonical_uri).map_err(|msg| (INVALID_PARAMS, msg))?;

    let text = match target {
        ResourceTarget::Memories => {
            collect_memories_text(
                hub,
                principal,
                VaultSelector::all(),
                None,
                MAX_RESOURCE_TEXT_BYTES,
                map_hub_error,
            )
            .await?
        }
        ResourceTarget::VaultMemories(vault) => {
            collect_memories_text(
                hub,
                principal,
                VaultSelector::only([vault]),
                None,
                MAX_RESOURCE_TEXT_BYTES,
                map_hub_error,
            )
            .await?
        }
        ResourceTarget::Document(id) => {
            collect_source_text(
                hub,
                principal,
                SourceRef::Document { id },
                MAX_RESOURCE_TEXT_BYTES,
                map_hub_error,
            )
            .await?
        }
        ResourceTarget::Passage(pid) => {
            collect_source_text(
                hub,
                principal,
                SourceRef::Passage(pid),
                MAX_RESOURCE_TEXT_BYTES,
                map_hub_error,
            )
            .await?
        }
    };

    Ok(json!({
        "contents": [
            {
                "uri": canonical_uri,
                "mimeType": "text/plain",
                "text": text,
            }
        ]
    }))
}

/// Paginate [`Hub::read`] across `page.next` with a cursor cycle guard up to
/// `max_bytes`, appending an explicit `nextCursor` continuation footer when
/// additional pages remain so truncation is never silent.
pub(crate) async fn collect_source_text(
    hub: &Hub,
    principal: &Principal,
    source_ref: SourceRef,
    max_bytes: usize,
    map_err: fn(HubError) -> (i64, String),
) -> Result<String, (i64, String)> {
    let mut text = String::new();
    let mut cursor: Option<Cursor> = None;
    let mut seen_cursors: HashSet<String> = HashSet::new();
    let mut item_count = 0usize;

    loop {
        let page = hub
            .read(principal, source_ref.clone(), cursor.take())
            .await
            .map_err(map_err)?;

        for chunk in &page.items {
            if item_count > 0 {
                text.push_str("\n\n");
            }
            let _ = writeln!(text, "# {} (id={})", chunk.document.title, chunk.id);
            text.push_str(chunk.text.trim());
            item_count = item_count.saturating_add(1);
        }

        let Some(next) = page.next else {
            break;
        };
        if !seen_cursors.insert(next.as_str().to_owned()) {
            let _ = write!(
                text,
                "\n\n[pagination stopped: repeated cursor '{next}'; use tool `read` with nextCursor: {next}]"
            );
            break;
        }
        if text.len() >= max_bytes {
            let _ = write!(
                text,
                "\n\n[truncated at {max_bytes} bytes; more content available via tool `read` with nextCursor: {next}]"
            );
            break;
        }
        cursor = Some(next);
    }

    if item_count == 0 {
        return Ok("No source text returned.".to_owned());
    }
    Ok(text)
}

/// Paginate [`Hub::recall`] across `page.next` with a cursor cycle guard up to
/// `max_bytes`, appending an explicit `nextCursor` continuation footer when
/// additional pages remain so truncation is never silent.
pub(crate) async fn collect_memories_text(
    hub: &Hub,
    principal: &Principal,
    vaults: VaultSelector,
    topic: Option<String>,
    max_bytes: usize,
    map_err: fn(HubError) -> (i64, String),
) -> Result<String, (i64, String)> {
    let mut text = String::new();
    let mut cursor: Option<Cursor> = None;
    let mut seen_cursors: HashSet<String> = HashSet::new();
    let mut item_count = 0usize;

    loop {
        let mut query = RecallQuery::new(vaults.clone());
        if let Some(ref topic_text) = topic {
            query = query.with_text(topic_text.clone());
        }
        if let Some(active_cursor) = cursor.take() {
            query = query.with_cursor(active_cursor);
        }

        let page = hub.recall(principal, query).await.map_err(map_err)?;

        for fact in &page.items {
            if item_count > 0 {
                text.push('\n');
            }
            let _ = write!(
                text,
                "- [{}] {} (id={})",
                fact.kind,
                fact.statement.trim(),
                fact.id
            );
            item_count = item_count.saturating_add(1);
        }

        let Some(next) = page.next else {
            break;
        };
        if !seen_cursors.insert(next.as_str().to_owned()) {
            let _ = write!(
                text,
                "\n\n[pagination stopped: repeated cursor '{next}'; use tool `recall` with nextCursor: {next}]"
            );
            break;
        }
        if text.len() >= max_bytes {
            let _ = write!(
                text,
                "\n\n[truncated at {max_bytes} bytes; more memories available via tool `recall` with nextCursor: {next}]"
            );
            break;
        }
        cursor = Some(next);
    }

    if item_count == 0 {
        return Ok("No remembered facts in scope.".to_owned());
    }
    Ok(text)
}

fn map_hub_error(err: HubError) -> (i64, String) {
    match err {
        HubError::NotFound => (RESOURCE_NOT_FOUND, "resource not found".to_owned()),
        HubError::Denied(denied) => (INVALID_PARAMS, denied.to_string()),
        HubError::InvalidQuery(msg) => (INVALID_PARAMS, msg),
        HubError::InvalidCursor => (INVALID_PARAMS, "invalid cursor".to_owned()),
        HubError::FeatureDisabled => (RESOURCE_NOT_FOUND, "resource feature disabled".to_owned()),
        HubError::TimedOut => (INTERNAL_ERROR, "hub request timed out".to_owned()),
        HubError::Internal(_) => (INTERNAL_ERROR, "internal hub error".to_owned()),
        other => (INTERNAL_ERROR, other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_resource_uris_and_rejects_traversal_userinfo_and_empty_segments() {
        assert_eq!(
            parse_resource_uri("sourcework://memories"),
            Ok(ResourceTarget::Memories)
        );
        assert_eq!(
            parse_resource_uri("  sourcework://memories  "),
            Ok(ResourceTarget::Memories)
        );
        assert_eq!(
            parse_resource_uri("sourcework://document/doc%201"),
            Ok(ResourceTarget::Document("doc 1".to_owned()))
        );
        assert_eq!(
            parse_resource_uri("sourcework://passage/p-42"),
            PassageId::new("p-42")
                .map(ResourceTarget::Passage)
                .map_err(|e| e.to_string())
        );
        assert_eq!(
            parse_resource_uri("sourcework://vault/work/memories"),
            VaultId::new("work")
                .map(ResourceTarget::VaultMemories)
                .map_err(|e| e.to_string())
        );

        for invalid in [
            "https://example.com/doc",
            "sourcework://document/..",
            "sourcework://document/foo/../doc-1",
            "sourcework://document/./doc-1",
            "sourcework://document/a%2Fb",
            "sourcework://document/a%00b",
            "sourcework://unknown/1",
            "sourcework://user:pass@document/doc-1",
            "sourcework://user@memories",
            "sourcework://memories/",
            "sourcework://document/doc-1/",
            "sourcework://document///doc-1",
            "sourcework://vault//memories",
            "sourcework://vault/work/memories/",
        ] {
            assert!(
                parse_resource_uri(invalid).is_err(),
                "expected URI rejection for '{invalid}'"
            );
        }
    }
}
