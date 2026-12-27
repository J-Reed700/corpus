//! Compact cross-turn tool-work summary builder.
//!
//! Because raw tool transcripts are not stored verbatim in conversation
//! history, a turn that stops early (e.g. hitting `OUT_OF_ROUNDS_NOTE` or
//! `OUT_OF_TIME_NOTE`) would otherwise lose all record of what files, ranges,
//! URLs, queries, and dead-end errors it already tried when the user replies
//! `"continue"`. [`TurnWorkSummary`] captures a bounded, newest-first working
//! state that persists in assistant message metadata and replays into the next
//! turn's context.

use super::loop_guard::ToolOutcome;
use crate::application::ports::llm_port::{chars_within_tokens, DEFAULT_CHARS_PER_TOKEN};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Metadata JSON key under which [`TurnWorkSummary`] is stored on assistant
/// messages.
pub const WORK_SUMMARY_METADATA_KEY: &str = "workSummary";

/// Default minimum rendered character budget for the smallest usable context
/// window (4,096 tokens: ~8% of window ≈ 300 tokens ≈ 1,200 chars). Larger
/// windows scale proportionally via [`TurnWorkSummary::render_for_context_window`].
const MIN_RENDERED_CHARS: usize = 1_200;

/// Fraction of the active model's context window allocated to replaying the
/// prior turn's structured tool-work summary on a continuation turn.
const WORK_SUMMARY_WINDOW_SHARE: f64 = 0.08;

/// One failed tool attempt recorded so a follow-up `"continue"` turn avoids
/// repeating the same dead end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FailedAttempt {
    pub tool: String,
    pub target: String,
    pub reason: String,
}

/// Compact working-state summary of the tool work performed during a turn.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnWorkSummary {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inspected: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub queries: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failed: Vec<FailedAttempt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<String>,
}

impl TurnWorkSummary {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.inspected.is_empty()
            && self.queries.is_empty()
            && self.failed.is_empty()
            && self.stop_reason.is_none()
    }

    /// Record the reason the turn stopped early (e.g. `"out_of_rounds"`,
    /// `"out_of_time"`, `"window_full"`, `"repeated_calls"`).
    pub fn set_stop_reason(&mut self, reason: impl Into<String>) {
        self.stop_reason = Some(reason.into());
    }

    /// Record one tool call's target, query, or failure outcome.
    ///
    /// Full deduplicated structured state is retained in metadata (newest at
    /// the tail); rendering fits the summary to the active model's context
    /// window via [`Self::render_for_context_window`].
    pub fn record_call(
        &mut self,
        tool: &str,
        arguments: &Value,
        outcome: ToolOutcome,
        error_excerpt: Option<&str>,
    ) {
        let target = describe_target(tool, arguments);
        if outcome == ToolOutcome::Failed {
            let reason = error_excerpt
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| truncate_one_line(s, 120))
                .unwrap_or_else(|| "failed".to_owned());
            let attempt = FailedAttempt {
                tool: tool.to_owned(),
                target: if target.is_empty() {
                    tool.to_owned()
                } else {
                    target
                },
                reason,
            };
            push_newest_unique(&mut self.failed, attempt);
            return;
        }

        if let Some(query) = arguments
            .get("query")
            .or_else(|| arguments.get("pattern"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|q| !q.is_empty())
        {
            let entry = format!("{tool}: {}", truncate_one_line(query, 80));
            push_newest_unique(&mut self.queries, entry);
        }

        if !target.is_empty() {
            push_newest_unique(&mut self.inspected, format!("{tool}({target})"));
        }
    }

    /// Parse a persisted [`TurnWorkSummary`] from an assistant message's
    /// metadata JSON object.
    pub fn from_metadata(metadata: &Value) -> Option<Self> {
        let raw = metadata.get(WORK_SUMMARY_METADATA_KEY)?;
        let summary: Self = serde_json::from_value(raw.clone()).ok()?;
        (!summary.is_empty()).then_some(summary)
    }

    /// Render a deterministic working-state block for replaying into a
    /// continuation turn using the minimum baseline window budget.
    pub fn render_for_continuation(&self) -> Option<String> {
        self.render_within_chars(MIN_RENDERED_CHARS)
    }

    /// Render a deterministic working-state block sized proportionally to the
    /// active model's context window (`context_tokens` at `chars_per_token`).
    pub fn render_for_context_window(
        &self,
        context_tokens: usize,
        chars_per_token: f64,
    ) -> Option<String> {
        let token_budget = ((context_tokens as f64) * WORK_SUMMARY_WINDOW_SHARE).floor() as usize;
        let char_budget = chars_within_tokens(
            token_budget,
            if chars_per_token.is_finite() && chars_per_token > 0.0 {
                chars_per_token
            } else {
                DEFAULT_CHARS_PER_TOKEN
            },
        )
        .max(MIN_RENDERED_CHARS);
        self.render_within_chars(char_budget)
    }

    /// Render the working-state block within `max_chars`, prioritizing the
    /// newest entries in each category when trimming is required so recent
    /// actions are never evicted before older ones.
    pub fn render_within_chars(&self, max_chars: usize) -> Option<String> {
        if self.is_empty() {
            return None;
        }
        let mut lines = Vec::new();
        lines.push("[Prior turn tool work summary]".to_owned());
        if let Some(reason) = self.stop_reason.as_deref() {
            lines.push(format!("- Stopped early: {reason}"));
        }
        let header_chars: usize = lines.iter().map(|l| l.chars().count() + 1).sum();
        let remaining = max_chars.saturating_sub(header_chars);

        let failed_strings: Vec<String> = self
            .failed
            .iter()
            .map(|f| format!("{}({}) -> {}", f.tool, f.target, f.reason))
            .collect();
        let categories: Vec<(&str, &[String])> = [
            ("- Inspected: ", self.inspected.as_slice()),
            ("- Queries run: ", self.queries.as_slice()),
            ("- Failed attempts: ", failed_strings.as_slice()),
        ]
        .into_iter()
        .filter(|(_, items)| !items.is_empty())
        .collect();

        if !categories.is_empty() {
            // Check if the full unclipped summary already fits within `max_chars`.
            let full_lines: Vec<String> = categories
                .iter()
                .map(|(prefix, items)| format!("{prefix}{}", items.join("; ")))
                .collect();
            let full_chars: usize = full_lines.iter().map(|l| l.chars().count() + 1).sum();
            if full_chars <= remaining {
                lines.extend(full_lines);
            } else {
                // Pack newest-first per category inside its fair share of `remaining`.
                let per_category = remaining / categories.len();
                for (prefix, items) in categories {
                    let budget = per_category.saturating_sub(prefix.chars().count() + 1);
                    let packed = pack_newest_entries(items, budget);
                    if !packed.is_empty() {
                        lines.push(format!("{prefix}{packed}"));
                    }
                }
            }
        }
        let joined = lines.join("\n");
        Some(truncate_chars(&joined, max_chars))
    }
}

/// Insert `item` at the newest (tail) position, deduplicating any earlier
/// occurrence without discarding older entries from structured state.
fn push_newest_unique<T: PartialEq>(list: &mut Vec<T>, item: T) {
    if let Some(existing) = list.iter().position(|entry| *entry == item) {
        list.remove(existing);
    }
    list.push(item);
}

/// Joins the newest entries from `items` (tail-first, rendered in chronological
/// order) that fit within `char_budget`, prefixing an omission count if older
/// entries did not fit.
fn pack_newest_entries(items: &[String], char_budget: usize) -> String {
    if items.is_empty() || char_budget == 0 {
        return String::new();
    }
    let mut kept_rev: Vec<&str> = Vec::new();
    let mut used = 0usize;
    // Reserve small room for a "(+N earlier) " note when truncating older items.
    let reserve_for_note = 20usize;
    for item in items.iter().rev() {
        let sep = if kept_rev.is_empty() { 0 } else { 2 };
        let cost = item.chars().count() + sep;
        let limit = if kept_rev.len() + 1 < items.len() {
            char_budget.saturating_sub(reserve_for_note)
        } else {
            char_budget
        };
        if !kept_rev.is_empty() && used + cost > limit {
            break;
        }
        kept_rev.push(item.as_str());
        used += cost;
    }
    kept_rev.reverse();
    let omitted = items.len().saturating_sub(kept_rev.len());
    let joined = kept_rev.join("; ");
    if omitted > 0 {
        truncate_chars(&format!("(+{omitted} earlier); {joined}"), char_budget)
    } else {
        truncate_chars(&joined, char_budget)
    }
}

fn describe_target(tool: &str, arguments: &Value) -> String {
    let Some(obj) = arguments.as_object() else {
        return String::new();
    };
    if let Some(path) = obj.get("path").and_then(Value::as_str).map(str::trim) {
        if !path.is_empty() {
            let mut parts = vec![truncate_one_line(path, 80)];
            if let Some(side) = obj.get("side").and_then(Value::as_str) {
                parts.push(side.to_owned());
            }
            match (
                obj.get("start_line").and_then(Value::as_u64),
                obj.get("end_line").and_then(Value::as_u64),
            ) {
                (Some(s), Some(e)) => parts.push(format!("L{s}-{e}")),
                (Some(s), None) => parts.push(format!("L{s}+")),
                _ => {}
            }
            return parts.join(":");
        }
    }
    if let Some(url) = obj.get("url").and_then(Value::as_str).map(str::trim) {
        if !url.is_empty() {
            return truncate_one_line(url, 90);
        }
    }
    if let Some(doc) = obj
        .get("document_id")
        .or_else(|| obj.get("document"))
        .and_then(Value::as_str)
        .map(str::trim)
    {
        if !doc.is_empty() {
            return truncate_one_line(doc, 60);
        }
    }
    if obj.is_empty() && !tool.is_empty() {
        return ".".to_owned();
    }
    String::new()
}

fn truncate_one_line(text: &str, max_chars: usize) -> String {
    let clean: String = text
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect();
    truncate_chars(clean.trim(), max_chars)
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (count, ch) in text.chars().enumerate() {
        if count >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn records_inspected_ranges_queries_and_failed_attempts_and_round_trips() {
        let mut summary = TurnWorkSummary::new();
        summary.record_call(
            "read_file",
            &json!({"path": "src/parser.rs", "start_line": 1, "end_line": 120}),
            ToolOutcome::Progress,
            None,
        );
        summary.record_call(
            "search_files",
            &json!({"query": "parse_token"}),
            ToolOutcome::Progress,
            None,
        );
        summary.record_call(
            "fetch_url_content",
            &json!({"url": "https://example.test/broken"}),
            ToolOutcome::Failed,
            Some("404 Not Found"),
        );
        summary.set_stop_reason("out_of_rounds");

        let rendered = summary.render_for_continuation();
        assert!(rendered.is_some());
        if let Some(text) = rendered {
            assert!(text.contains("src/parser.rs:L1-120"), "{text}");
            assert!(text.contains("search_files: parse_token"), "{text}");
            assert!(text.contains("https://example.test/broken"), "{text}");
            assert!(text.contains("404 Not Found"), "{text}");
            assert!(text.contains("out_of_rounds"), "{text}");
        }

        // Simulate full JSON metadata persistence + continuation replay decode.
        let persisted = serde_json::to_string(&json!({
            "sources": [],
            WORK_SUMMARY_METADATA_KEY: summary,
        }));
        assert!(persisted.is_ok());
        if let Ok(raw) = persisted {
            let decoded: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
            let parsed = TurnWorkSummary::from_metadata(&decoded);
            assert_eq!(parsed, Some(summary));
            let replayed = parsed.and_then(|s| s.render_for_continuation());
            assert!(replayed.as_deref().is_some_and(
                |text| text.contains("src/parser.rs:L1-120") && text.contains("out_of_rounds")
            ));
        }
    }

    #[test]
    fn retains_full_state_and_scales_rendered_continuation_to_model_window() {
        let mut summary = TurnWorkSummary::new();
        for idx in 0..60 {
            summary.record_call(
                "read_file",
                &json!({"path": format!("src/deep/module/file_{idx}.rs")}),
                ToolOutcome::Progress,
                None,
            );
        }
        // Full structured state is preserved without arbitrary item caps.
        assert_eq!(summary.inspected.len(), 60);
        assert!(summary.inspected.first().unwrap().contains("file_0.rs"));
        assert!(summary.inspected.last().unwrap().contains("file_59.rs"));

        // A small 4k window keeps the newest entries within its compact budget.
        let small = summary.render_for_context_window(4_096, 4.0).unwrap();
        assert!(small.chars().count() <= MIN_RENDERED_CHARS + 1);
        assert!(small.contains("file_59.rs"), "newest entry kept: {small}");

        // A 128k window renders all 60 inspected files without dropping early ones.
        let large = summary.render_for_context_window(131_072, 4.0).unwrap();
        assert!(
            large.contains("file_0.rs"),
            "128k window keeps oldest: {large}"
        );
        assert!(
            large.contains("file_59.rs"),
            "128k window keeps newest: {large}"
        );
    }

    #[test]
    fn empty_summary_renders_none() {
        let summary = TurnWorkSummary::new();
        assert!(summary.is_empty());
        assert_eq!(summary.render_for_continuation(), None);
        assert_eq!(
            TurnWorkSummary::from_metadata(&json!({WORK_SUMMARY_METADATA_KEY: summary})),
            None
        );
    }

    #[test]
    fn deduplicates_and_refreshes_position() {
        let mut summary = TurnWorkSummary::new();
        let a = json!({"path": "a.rs", "start_line": 1, "end_line": 10});
        let b = json!({"path": "b.rs", "start_line": 1, "end_line": 10});
        summary.record_call("read_file", &a, ToolOutcome::Progress, None);
        summary.record_call("read_file", &b, ToolOutcome::Progress, None);
        summary.record_call("read_file", &a, ToolOutcome::Progress, None);
        assert_eq!(summary.inspected.len(), 2);
        assert!(summary
            .inspected
            .last()
            .is_some_and(|item| item.contains("a.rs")));
    }
}
