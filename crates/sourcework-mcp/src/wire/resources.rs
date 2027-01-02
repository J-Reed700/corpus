//! MCP Resources foundation (`resources/list`, `resources/templates/list`,
//! `resources/read`) wired strictly through [`sourcework_hub::Hub`] read ports.
//!
//! Supported URI space:
//! - `sourcework://memories` — remembered facts across caller's granted scopes
//! - `sourcework://document/{documentId}` — source text of a granted document
//! - `sourcework://passage/{passageId}` — source text of a granted passage
//! - `sourcework://vault/{vaultId}/memories` — remembered facts within one vault

use std::fmt::Write as _;

use serde::Deserialize;
use serde_json::{json, Value};
use sourcework_hub::domain::{
    HubError, ListPage, MemoryFact, PassageId, Principal, RecallQuery, SourceRef, SourceText,
    VaultId, VaultSelector,
};
use sourcework_hub::{AvailableOperations, Hub};
use url::Url;

use crate::jsonrpc::{INTERNAL_ERROR, INVALID_PARAMS};

/// Standard MCP JSON-RPC error code when a requested resource URI is not found.
pub const RESOURCE_NOT_FOUND: i64 = -32002;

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

/// Parse and validate a `sourcework://` resource URI.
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
    if parsed.query().is_some() || parsed.fragment().is_some() || parsed.port().is_some() {
        return Err("resource uri must not contain port, query, or fragment".to_owned());
    }

    let Some(host) = parsed.host_str() else {
        return Err("resource uri is missing resource kind".to_owned());
    };
    let segments: Vec<&str> = parsed
        .path_segments()
        .map(|iter| iter.filter(|seg| !seg.is_empty()).collect())
        .unwrap_or_default();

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

    let target = parse_resource_uri(&parsed.uri).map_err(|msg| (INVALID_PARAMS, msg))?;

    let text = match target {
        ResourceTarget::Memories => {
            let page = hub
                .recall(principal, RecallQuery::new(VaultSelector::all()))
                .await
                .map_err(map_hub_error)?;
            format_memories(&page)
        }
        ResourceTarget::VaultMemories(vault) => {
            let page = hub
                .recall(principal, RecallQuery::new(VaultSelector::only([vault])))
                .await
                .map_err(map_hub_error)?;
            format_memories(&page)
        }
        ResourceTarget::Document(id) => {
            let page = hub
                .read(principal, SourceRef::Document { id }, None)
                .await
                .map_err(map_hub_error)?;
            format_source_text(&page)
        }
        ResourceTarget::Passage(pid) => {
            let page = hub
                .read(principal, SourceRef::Passage(pid), None)
                .await
                .map_err(map_hub_error)?;
            format_source_text(&page)
        }
    };

    Ok(json!({
        "contents": [
            {
                "uri": parsed.uri,
                "mimeType": "text/plain",
                "text": text,
            }
        ]
    }))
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

fn format_memories(page: &ListPage<MemoryFact>) -> String {
    if page.items.is_empty() {
        return "No remembered facts in scope.".to_owned();
    }
    let mut out = String::new();
    for (idx, fact) in page.items.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let _ = write!(
            out,
            "- [{}] {} (id={})",
            fact.kind,
            fact.statement.trim(),
            fact.id
        );
    }
    out
}

fn format_source_text(page: &ListPage<SourceText>) -> String {
    if page.items.is_empty() {
        return "No source text returned.".to_owned();
    }
    let mut out = String::new();
    for (idx, chunk) in page.items.iter().enumerate() {
        if idx > 0 {
            out.push_str("\n\n");
        }
        let _ = writeln!(out, "# {} (id={})", chunk.document.title, chunk.id);
        out.push_str(chunk.text.trim());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_resource_uris_and_rejects_traversal() {
        assert_eq!(
            parse_resource_uri("sourcework://memories"),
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

        assert!(parse_resource_uri("https://example.com/doc").is_err());
        assert!(parse_resource_uri("sourcework://document/..").is_err());
        assert!(parse_resource_uri("sourcework://document/a%2Fb").is_err());
        assert!(parse_resource_uri("sourcework://unknown/1").is_err());
    }
}
