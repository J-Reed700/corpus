//! What OpenAI-style Chat Completions and strict role-alternation providers
//! share across backends.

use crate::llm::engine::vision::user_parts;
use serde_json::{json, Value};
use sourcework_core::application::ports::llm_port::ContentPart;
use sourcework_core::shared::error::Result;

/// Synthetic user opener prepended when a non-system conversation transcript
/// begins with an `assistant` turn (which Anthropic rejects with HTTP 400 and
/// strict Jinja templates such as Mistral/Gemma refuse).
pub(crate) const ASSISTANT_FIRST_USER_PLACEHOLDER: &str = "[conversation context continues]";

/// A user message's parts as OpenAI Chat Completions content: each picture an
/// `image_url` data URI, each text a `text` part, in the order given.
pub(crate) fn openai_content_parts(role: &str, parts: &[ContentPart]) -> Result<Vec<Value>> {
    user_parts(role, parts, |part| match part {
        ContentPart::Text { text } => json!({"type":"text","text":text}),
        ContentPart::Image(image) => {
            json!({"type":"image_url","image_url":{"url":image.data_uri()}})
        }
    })
}

/// Enforces the cross-provider conversation role invariants before
/// serialization (Anthropic Messages, Google Gemini OpenAI-compat, llama.cpp):
/// 1. Leading `system` messages stay untouched at the front.
/// 2. The first non-system turn is always `user` (never `assistant`-first).
/// 3. Consecutive same-role `user` or `assistant` messages are merged cleanly,
///    preserving text, multimodal/Anthropic content-block arrays, and OpenAI
///    `tool_calls`, while leaving `tool` messages distinct by `tool_call_id`.
pub(crate) fn normalize_conversation_roles(messages: Vec<Value>) -> Vec<Value> {
    normalize_roles_inner(messages, true)
}

/// Same as [`normalize_conversation_roles`], except an isolated leading
/// assistant `tool_calls` replay (without a preceding user turn) stays at index
/// 0 for `/v1/chat/completions` callers that replay a tool round directly.
pub(crate) fn normalize_conversation_roles_for_chat_completions(
    messages: Vec<Value>,
) -> Vec<Value> {
    normalize_roles_inner(messages, false)
}

fn normalize_roles_inner(messages: Vec<Value>, prepend_before_tool_calls: bool) -> Vec<Value> {
    let mut system_prefix = Vec::new();
    let mut rest = Vec::with_capacity(messages.len());
    let mut in_prefix = true;
    for msg in messages {
        if in_prefix && msg.get("role").and_then(Value::as_str) == Some("system") {
            system_prefix.push(msg);
        } else {
            in_prefix = false;
            rest.push(msg);
        }
    }

    let mut normalized: Vec<Value> = Vec::with_capacity(rest.len() + 1);
    for msg in rest {
        let role = msg.get("role").and_then(Value::as_str);
        let can_merge = matches!(role, Some("user" | "assistant"))
            && normalized
                .last()
                .and_then(|prev| prev.get("role").and_then(Value::as_str))
                == role;
        if can_merge {
            if let Some(prev) = normalized.last_mut() {
                merge_same_role_message(prev, msg);
                continue;
            }
        }
        normalized.push(msg);
    }

    let leading_assistant = normalized.first().is_some_and(|m| {
        m.get("role").and_then(Value::as_str) == Some("assistant")
            && (prepend_before_tool_calls
                || m.get("tool_calls")
                    .and_then(Value::as_array)
                    .is_none_or(Vec::is_empty))
    });
    if leading_assistant {
        normalized.insert(
            0,
            json!({"role": "user", "content": ASSISTANT_FIRST_USER_PLACEHOLDER}),
        );
    }

    system_prefix.extend(normalized);
    system_prefix
}

fn merge_same_role_message(target: &mut Value, incoming: Value) {
    let (Some(target_obj), Some(mut incoming_obj)) =
        (target.as_object_mut(), incoming.as_object().cloned())
    else {
        return;
    };

    if let Some(incoming_content) = incoming_obj.remove("content") {
        match (target_obj.get_mut("content"), incoming_content) {
            (_, Value::Null) => {}
            (Some(Value::Null), other) | (None, other) => {
                target_obj.insert("content".into(), other);
            }
            (Some(Value::String(existing)), Value::String(next)) => {
                if existing.is_empty() {
                    *existing = next;
                } else if !next.is_empty() {
                    existing.push_str("\n\n");
                    existing.push_str(&next);
                }
            }
            (Some(Value::Array(existing)), Value::Array(next)) => {
                existing.extend(next);
            }
            (Some(Value::Array(existing)), Value::String(next)) => {
                if !next.is_empty() {
                    existing.push(json!({"type": "text", "text": next}));
                }
            }
            (Some(Value::String(existing)), Value::Array(next)) => {
                let mut blocks = Vec::with_capacity(next.len() + 1);
                if !existing.is_empty() {
                    blocks.push(json!({"type": "text", "text": existing.clone()}));
                }
                blocks.extend(next);
                target_obj.insert("content".into(), Value::Array(blocks));
            }
            _ => {}
        }
    }

    if let Some(Value::Array(next_calls)) = incoming_obj.remove("tool_calls") {
        if !next_calls.is_empty() {
            match target_obj
                .get_mut("tool_calls")
                .and_then(Value::as_array_mut)
            {
                Some(existing) => existing.extend(next_calls),
                None => {
                    target_obj.insert("tool_calls".into(), Value::Array(next_calls));
                }
            }
        }
    }

    if let Some(Value::String(next_reasoning)) = incoming_obj.remove("reasoning_content") {
        if !next_reasoning.is_empty() {
            match target_obj
                .get("reasoning_content")
                .and_then(Value::as_str)
                .map(str::to_owned)
            {
                Some(existing) if !existing.is_empty() => {
                    target_obj.insert(
                        "reasoning_content".into(),
                        Value::String(format!("{existing}\n\n{next_reasoning}")),
                    );
                }
                _ => {
                    target_obj.insert("reasoning_content".into(), Value::String(next_reasoning));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_assistant_first_and_merges_consecutive_same_role_messages() {
        let normalized = normalize_conversation_roles(vec![
            json!({"role": "system", "content": "Policy"}),
            json!({"role": "assistant", "content": "Summary"}),
            json!({"role": "assistant", "content": "Prior reply"}),
            json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "c1", "content": "raw"}]}),
            json!({"role": "user", "content": "Answer now."}),
        ]);
        assert_eq!(normalized.len(), 4);
        assert_eq!(normalized[0]["role"], "system");
        assert_eq!(normalized[1]["role"], "user");
        assert_eq!(normalized[1]["content"], ASSISTANT_FIRST_USER_PLACEHOLDER);
        assert_eq!(normalized[2]["role"], "assistant");
        assert_eq!(normalized[2]["content"], "Summary\n\nPrior reply");
        assert_eq!(normalized[3]["role"], "user");
        assert_eq!(
            normalized[3]["content"],
            json!([
                {"type": "tool_result", "tool_use_id": "c1", "content": "raw"},
                {"type": "text", "text": "Answer now."}
            ])
        );
    }

    #[test]
    fn preserves_distinct_tool_role_messages_while_merging_adjacent_users() {
        let normalized = normalize_conversation_roles(vec![
            json!({"role": "user", "content": "First"}),
            json!({"role": "user", "content": "Second"}),
            json!({"role": "assistant", "content": null, "tool_calls": [{"id": "1"}]}),
            json!({"role": "tool", "tool_call_id": "1", "content": "r1"}),
            json!({"role": "tool", "tool_call_id": "2", "content": "r2"}),
            json!({"role": "user", "content": "Final instruction"}),
        ]);
        let roles: Vec<_> = normalized
            .iter()
            .map(|m| m["role"].as_str().unwrap())
            .collect();
        assert_eq!(roles, ["user", "assistant", "tool", "tool", "user"]);
        assert_eq!(normalized[0]["content"], "First\n\nSecond");
    }
}
