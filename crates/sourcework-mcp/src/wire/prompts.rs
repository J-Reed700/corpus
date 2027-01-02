//! MCP Prompts foundation (`prompts/list`, `prompts/get`) backed by
//! [`sourcework_hub::Hub`] read ports.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::Deserialize;
use serde_json::{json, Value};
use sourcework_hub::domain::{
    HubError, PassageQuery, Principal, RecallQuery, SourceRef, VaultId, VaultSelector,
};
use sourcework_hub::{AvailableOperations, Hub};

use crate::jsonrpc::{INTERNAL_ERROR, INVALID_PARAMS};

pub const PROMPT_SEARCH_LIBRARY: &str = "search-library";
pub const PROMPT_RECALL_CONTEXT: &str = "recall-context";
pub const PROMPT_REVIEW_SOURCE: &str = "review-source";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GetPromptParams {
    name: String,
    #[serde(default)]
    arguments: BTreeMap<String, String>,
}

/// Lists prompts available to the authenticated principal.
pub fn list_prompts(available: AvailableOperations) -> Value {
    let mut prompts = Vec::new();

    if available.search {
        prompts.push(json!({
            "name": PROMPT_SEARCH_LIBRARY,
            "title": "Search Sourcework Library",
            "description": "Search granted vaults and build a grounded synthesis prompt with cited passages.",
            "arguments": [
                {
                    "name": "query",
                    "description": "Search query to look up in the library.",
                    "required": true,
                },
                {
                    "name": "vault",
                    "description": "Optional vault ID to narrow the search.",
                    "required": false,
                },
            ],
        }));
    }

    if available.recall {
        prompts.push(json!({
            "name": PROMPT_RECALL_CONTEXT,
            "title": "Recall Memory Context",
            "description": "Gather remembered facts from granted scopes as structured working context.",
            "arguments": [
                {
                    "name": "topic",
                    "description": "Optional topic filter over remembered facts.",
                    "required": false,
                },
                {
                    "name": "vault",
                    "description": "Optional vault ID to scope recalled memories.",
                    "required": false,
                },
            ],
        }));
    }

    if available.read {
        prompts.push(json!({
            "name": PROMPT_REVIEW_SOURCE,
            "title": "Review Source Document",
            "description": "Load a granted source document and prepare a critical reading prompt.",
            "arguments": [
                {
                    "name": "documentId",
                    "description": "Identifier of the document to review.",
                    "required": true,
                },
            ],
        }));
    }

    json!({ "prompts": prompts })
}

/// Executes an MCP `prompts/get` request through the hub's authorized read ports.
pub async fn get_prompt(
    hub: &Hub,
    principal: &Principal,
    params: Option<Value>,
) -> Result<Value, (i64, String)> {
    let Some(raw_params) = params else {
        return Err((INVALID_PARAMS, "missing prompts/get params".to_owned()));
    };
    let parsed: GetPromptParams = serde_json::from_value(raw_params)
        .map_err(|err| (INVALID_PARAMS, format!("invalid prompts/get params: {err}")))?;

    match parsed.name.as_str() {
        PROMPT_SEARCH_LIBRARY => build_search_prompt(hub, principal, &parsed.arguments).await,
        PROMPT_RECALL_CONTEXT => build_recall_prompt(hub, principal, &parsed.arguments).await,
        PROMPT_REVIEW_SOURCE => build_review_source_prompt(hub, principal, &parsed.arguments).await,
        other => Err((INVALID_PARAMS, format!("unknown prompt: {other}"))),
    }
}

async fn build_search_prompt(
    hub: &Hub,
    principal: &Principal,
    args: &BTreeMap<String, String>,
) -> Result<Value, (i64, String)> {
    let query_text = require_arg(args, "query")?;
    let vaults = parse_optional_vault(args.get("vault"))?;
    let page = hub
        .search(principal, PassageQuery::new(query_text.clone(), vaults))
        .await
        .map_err(map_hub_error)?;

    let mut prompt = format!(
        "Answer the following question grounded strictly in the retrieved Sourcework passages and cite passage IDs.\n\nQuery: {query_text}\n\n"
    );
    if page.items.is_empty() {
        prompt.push_str("Retrieved passages: (none found)");
    } else {
        prompt.push_str("Retrieved passages:\n");
        for (idx, passage) in page.items.iter().enumerate() {
            let _ = writeln!(
                prompt,
                "[{}] {} (id={})\n{}",
                idx + 1,
                passage.document.title,
                passage.id,
                passage.text.trim()
            );
        }
    }

    Ok(json!({
        "description": "Grounded library search prompt with retrieved citations.",
        "messages": [
            {
                "role": "user",
                "content": {
                    "type": "text",
                    "text": prompt.trim_end(),
                },
            }
        ],
    }))
}

async fn build_recall_prompt(
    hub: &Hub,
    principal: &Principal,
    args: &BTreeMap<String, String>,
) -> Result<Value, (i64, String)> {
    let vaults = parse_optional_vault(args.get("vault"))?;
    let mut query = RecallQuery::new(vaults);
    if let Some(topic) = args
        .get("topic")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        query = query.with_text(topic.to_owned());
    }
    let page = hub.recall(principal, query).await.map_err(map_hub_error)?;

    let mut prompt =
        String::from("Use the following remembered facts from Sourcework as active context:\n\n");
    if page.items.is_empty() {
        prompt.push_str("(no matching remembered facts)");
    } else {
        for fact in &page.items {
            let _ = writeln!(
                prompt,
                "- [{}] {} (id={})",
                fact.kind,
                fact.statement.trim(),
                fact.id
            );
        }
    }

    Ok(json!({
        "description": "Working memory briefing from granted Sourcework scopes.",
        "messages": [
            {
                "role": "user",
                "content": {
                    "type": "text",
                    "text": prompt.trim_end(),
                },
            }
        ],
    }))
}

async fn build_review_source_prompt(
    hub: &Hub,
    principal: &Principal,
    args: &BTreeMap<String, String>,
) -> Result<Value, (i64, String)> {
    let document_id = require_arg(args, "documentId")?;
    let page = hub
        .read(
            principal,
            SourceRef::Document {
                id: document_id.clone(),
            },
            None,
        )
        .await
        .map_err(map_hub_error)?;

    let mut prompt = format!(
        "Summarize the key claims, evidence, and open questions in Sourcework document `{document_id}`:\n\n"
    );
    for chunk in &page.items {
        let _ = writeln!(
            prompt,
            "## {} (passage={})\n{}\n",
            chunk.document.title,
            chunk.id,
            chunk.text.trim()
        );
    }

    Ok(json!({
        "description": "Source document reading and synthesis prompt.",
        "messages": [
            {
                "role": "user",
                "content": {
                    "type": "text",
                    "text": prompt.trim_end(),
                },
            }
        ],
    }))
}

fn require_arg(args: &BTreeMap<String, String>, name: &str) -> Result<String, (i64, String)> {
    match args.get(name).map(|s| s.trim()) {
        Some(value) if !value.is_empty() => Ok(value.to_owned()),
        _ => Err((
            INVALID_PARAMS,
            format!("missing required prompt argument '{name}'"),
        )),
    }
}

fn parse_optional_vault(raw: Option<&String>) -> Result<VaultSelector, (i64, String)> {
    let Some(value) = raw.map(|s| s.trim()).filter(|s| !s.is_empty()) else {
        return Ok(VaultSelector::all());
    };
    let vault = VaultId::new(value.to_owned()).map_err(|err| (INVALID_PARAMS, err.to_string()))?;
    Ok(VaultSelector::only([vault]))
}

fn map_hub_error(err: HubError) -> (i64, String) {
    match err {
        HubError::Denied(denied) => (INVALID_PARAMS, denied.to_string()),
        HubError::NotFound => (INVALID_PARAMS, "requested source not found".to_owned()),
        HubError::InvalidQuery(msg) => (INVALID_PARAMS, msg),
        HubError::TimedOut => (INTERNAL_ERROR, "hub request timed out".to_owned()),
        HubError::Internal(_) => (INTERNAL_ERROR, "internal hub error".to_owned()),
        other => (INTERNAL_ERROR, other.to_string()),
    }
}
