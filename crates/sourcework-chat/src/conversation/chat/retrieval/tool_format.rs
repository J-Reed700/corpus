use sourcework_core::application::contracts::images::{FindImageOutput, NO_PICTURE_NOTE};
use sourcework_core::application::contracts::settings::ToolOutputSettingsDto;
use sourcework_core::application::contracts::tools::FunctionResult;
use sourcework_core::application::contracts::tools::{
    CustomQueryToolOutput, GetDocumentOutput, SemanticSearchOutput, WikiSearchOutput,
    WikiSummaryOutput,
};
use sourcework_core::application::contracts::web::{FetchUrlContentOutput, WebSearchOutput};
use sourcework_core::application::ports::turn_source::SourcePassages;
use sourcework_core::shared::error::Result;
use sourcework_core::shared::text::safe_truncate;
use std::collections::HashMap;

use super::rendered::{Passage, Rendered};
use super::source_citations::library_chunk_id;
use super::source_names::marker;
use crate::conversation::chat::history_tools::view as history_view;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use sourcework_core::application::services::tool_handles::{CallView, SourceBody, SourceResult};

mod library_views;

/// Room kept at the end of a result for the line saying what had to be left
/// out of it, so that line always fits.
const OMISSION_NOTE_CHARS: usize = 240;

/// The least a result is given, however full the window: room for the note
/// saying what was left out and where it is.
const MIN_RESULT_CHARS: usize = 2 * OMISSION_NOTE_CHARS;

/// A tool's result as the model reads it, in at most `allowance` characters
/// (its share of the window; see `tool_result_allowance`). When it does not
/// fit, it says what was left out and how to reach it. `page_offset` is where
/// a fetched page's text starts. `citations` holds the turn's numbers by chunk:
/// a library result is shown under its own, since a list numbered from one
/// would read as the passages the turn already holds. `call` names what the
/// result shows and where it stopped, so the model never reads an id or an offset.
/// Besides the text, it gives where in it each labelled source's own text is.
/// Fails when a thing the result shows cannot be named.
pub(in crate::conversation::chat) fn format_tool_result(
    tool_name: &str,
    result: &FunctionResult,
    settings: &ToolOutputSettingsDto,
    allowance: usize,
    page_offset: usize,
    citations: &HashMap<String, u32>,
    call: &CallView<'_>,
) -> Result<Rendered> {
    let allowance = allowance.max(MIN_RESULT_CHARS);
    if !result.success {
        return Ok(format!(
            "Error: {}",
            result.error_message.as_deref().unwrap_or("Unknown error")
        )
        .into());
    }
    let Some(data) = &result.data else {
        return Ok("No data returned.".to_string().into());
    };
    let templates = &settings.templates;
    let rendered = match tool_name {
        "get_document" => shaped(data).map(|document| {
            render_document(&document, &templates.get_document_template, allowance, call)
                .map(Rendered::from)
        }),
        "semantic_search" => shaped(data).map(|found| {
            let template = &templates.semantic_search_template;
            render_library_search(&found, template, allowance, citations, call)
        }),
        "wiki_search" => shaped(data).map(|found| Ok(render_wiki_search(&found, allowance).into())),
        "wiki_summary" => {
            shaped(data).map(|summary| Ok(render_wiki_summary(&summary, allowance).into()))
        }
        "fetch_url_content" => shaped(data).map(|page| {
            render_fetched_page(&page, allowance, page_offset, call).map(Rendered::from)
        }),
        "web_search" => {
            shaped(data).map(|found| render_web_search(&found, allowance, call).map(Rendered::from))
        }
        "find_image" => shaped(data).map(|found| render_pictures(&found, call).map(Rendered::from)),
        _ => None,
    };
    match rendered {
        Some(rendered) => rendered,
        None => render_other(
            tool_name,
            data,
            &templates.default_template,
            allowance,
            call,
        )
        .map(Rendered::from),
    }
}

/// `data` as the result a tool's name promises. A custom tool can carry the name
/// of a built-in one, and then its result is shown as any other tool's is.
fn shaped<T: DeserializeOwned>(data: &Value) -> Option<T> {
    T::deserialize(data).ok()
}

/// The part of a document that was read, and where the next one starts.
fn render_document(
    document: &GetDocumentOutput,
    template: &str,
    allowance: usize,
    call: &CallView<'_>,
) -> Result<String> {
    let title = document
        .metadata
        .as_ref()
        .map(|m| m.filename.as_str())
        .unwrap_or("Unknown");
    let chunk_count = document
        .metadata
        .as_ref()
        .map(|m| m.chunk_count)
        .unwrap_or(0);
    // The part as the tool returned it. The tool loop sizes a part
    // to this call's allowance before it runs, so the part is whole
    // here and the next one carries on from `next_offset`.
    let truncated_note = if document.content_truncated {
        "\n(Note: the document continues past this part)"
    } else {
        ""
    };
    let shown_end = document.offset + document.content.chars().count();
    let name = call.handles().document(&document.document_id)?;
    let read_on_from =
        |at: usize| call.read_on(&[("offset", json!(at)), ("max_content_length", json!(null))]);
    let mut pagination_line = String::new();
    if document.offset > 0 || document.next_offset.is_some() {
        pagination_line = format!(
            "\nCharacters {} to {shown_end} of {}",
            document.offset, document.total_chars
        );
        if let Some(next_offset) = document.next_offset {
            pagination_line.push_str(&format!(
                "\n{}",
                call.read_on_line(&read_on_from(next_offset)?)
            ));
        }
    }
    let render = |excerpt: &str| {
        let mut rendered = template
            .replace("{document_id}", &name)
            .replace("{title}", title)
            .replace("{chunk_count}", &chunk_count.to_string())
            .replace("{excerpt}", excerpt)
            .replace("{truncated}", truncated_note);
        rendered.push_str(&pagination_line);
        rendered
    };
    let rendered = render(&document.content);
    if rendered.chars().count() <= allowance {
        return Ok(rendered);
    }
    // A part larger than this call's room: the model asked for more
    // than the window holds. Show what fits and say where the rest
    // starts, so it is the next read rather than lost.
    let framing = render("").chars().count() + OMISSION_NOTE_CHARS;
    let room = allowance.saturating_sub(framing);
    let shown = safe_truncate(&document.content, room);
    let next = document.offset + shown.chars().count();
    let mut rendered = render(&shown);
    rendered.push_str(&format!(
        "\n[Only characters {} to {next} of this part fit this result. {}]",
        document.offset,
        call.read_on_line(&read_on_from(next)?)
    ));
    Ok(keep_note(&rendered, allowance))
}

/// The passages a search of the library found, each under the turn's number for it.
fn render_library_search(
    found: &SemanticSearchOutput,
    template: &str,
    allowance: usize,
    citations: &HashMap<String, u32>,
    call: &CallView<'_>,
) -> Result<Rendered> {
    let blocks: Vec<Block> = found
        .results
        .iter()
        .map(|hit| {
            let number = citations.get(&library_chunk_id(hit));
            let label = number.map_or_else(|| "-".to_owned(), |number| marker(*number));
            let name = call.handles().document(&hit.document_id)?;
            Ok(Block::new(
                format!("{label} {} {name} (score: {:.3})", hit.filename, hit.score),
                format!("Excerpt: {}", hit.snippet.trim()),
                number.is_some(),
            ))
        })
        .collect::<Result<_>>()?;
    if blocks.is_empty() {
        return Ok("Search returned no results.".to_string().into());
    }
    let fill = |results: Rendered, shown: usize| -> Rendered {
        let filled = template
            .replace("{total_found}", &found.total_found.to_string())
            .replace("{shown}", &shown.to_string());
        match filled.split_once("{results}") {
            Some((before, after)) => {
                let after = after.replace("{results}", &results.text);
                results.wrapped(before, &after)
            }
            None => filled.into(),
        }
    };
    let framing = fill(Rendered::default(), blocks.len()).text.chars().count();
    // Results past this page are a call away, and the result says
    // which: without an offset, the 51st hit could never be read.
    let more = match found.next_offset {
        Some(next) => format!(
            "\n[More results may follow. {}]",
            call.read_on_line(&call.read_on(&[("offset", json!(next))])?)
        ),
        None => String::new(),
    };
    let (results, shown) = fit_labelled(
        &blocks,
        allowance.saturating_sub(framing + more.chars().count()),
        "Call get_document with a name above to read a document, or search again more narrowly.",
    );
    let mut rendered = fill(results, shown);
    rendered.append(more.into());
    Ok(keep_labelled_note(rendered, allowance))
}

fn render_wiki_search(found: &WikiSearchOutput, allowance: usize) -> String {
    if found.results.is_empty() {
        return "Wikipedia search returned no results.".to_string();
    }
    let blocks: Vec<String> = found
        .results
        .iter()
        .enumerate()
        .map(|(idx, item)| {
            format!(
                "[{}] {} ({})\nSnippet: {}",
                idx + 1,
                item.title,
                item.url,
                item.snippet.trim()
            )
        })
        .collect();
    let (text, _) = fit_blocks(
        &blocks,
        allowance,
        "Search again more narrowly to see them.",
    );
    keep_note(&text, allowance)
}

fn render_wiki_summary(summary: &WikiSummaryOutput, allowance: usize) -> String {
    let rendered = format!(
        "{} ({})\nLanguage: {}\nSummary: {}",
        summary.title, summary.url, summary.language, summary.extract
    );
    fit_text(&rendered, allowance)
}

fn render_web_search(
    found: &WebSearchOutput,
    allowance: usize,
    call: &CallView<'_>,
) -> Result<String> {
    let heading = format!(
        "Web results for \"{}\" ({}):",
        found.query,
        found.results.len()
    );
    let blocks: Vec<String> = found
        .results
        .iter()
        .enumerate()
        .map(|(index, result)| {
            format!(
                "[{}] {}\nURL: {}\n{}",
                index + 1,
                result.title,
                result.url,
                result.snippet.trim()
            )
        })
        .collect();
    let more = more_results_note(found, call)?;
    let (text, _) = fit_blocks(
        &blocks,
        allowance.saturating_sub(heading.chars().count() + 2 + more.chars().count()),
        "Search again more narrowly to see them.",
    );
    Ok(keep_note(&format!("{heading}\n\n{text}{more}"), allowance))
}

/// The pictures found, each by the name the model shows it with.
fn render_pictures(found: &FindImageOutput, call: &CallView<'_>) -> Result<String> {
    let mut lines: Vec<String> = found
        .images
        .iter()
        .map(|image| {
            let name = call.handles().picture(&image.markdown)?;
            let dimensions = format!("{}×{}", image.width, image.height);
            let details = [
                image.caption.as_str(),
                image.source_title.as_deref().unwrap_or_default(),
                image.license.as_deref().unwrap_or_default(),
                dimensions.as_str(),
            ]
            .iter()
            .filter(|part| !part.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(" · ");
            Ok(match name {
                Some(name) => format!("{name} {details}"),
                None => details,
            })
        })
        .collect::<Result<_>>()?;
    if let Some(note) = found.note.as_deref().filter(|note| !note.is_empty()) {
        lines.push(note.to_owned());
    }
    Ok(if lines.is_empty() {
        NO_PICTURE_NOTE.to_owned()
    } else {
        lines.join("\n")
    })
}

/// A result with no layout of its own: a library view, a custom tool's answer,
/// or its JSON.
fn render_other(
    tool_name: &str,
    data: &Value,
    template: &str,
    allowance: usize,
    call: &CallView<'_>,
) -> Result<String> {
    if let Some(text) = viewed(tool_name, data, call)? {
        return Ok(fit_text(&text, allowance));
    }
    if let Some(output) = shaped::<CustomQueryToolOutput>(data) {
        let rendered = format!(
            "Custom tool '{}' response from {}:\n{}",
            output.tool_name,
            output.request_url,
            serde_json::to_string(&output.data).unwrap_or_else(|_| "{}".to_string())
        );
        return Ok(fit_text(&rendered, allowance));
    }
    let fallback = serde_json::to_string(data).unwrap_or_else(|_| "null".to_string());
    let rendered = template.replace("{json}", &fallback);
    let more = if tool_name == "find_sources" {
        match shaped(data) {
            Some(found) => more_results_note(&found, call)?,
            None => String::new(),
        }
    } else {
        String::new()
    };
    let body = fit_text(&rendered, allowance.saturating_sub(more.chars().count()));
    Ok(format!("{body}{more}"))
}

/// A turn source's result as the model reads it, in at most `allowance`
/// characters: its text as it is, or its passages each under the turn's
/// number for it, with the line that says how to read on when the result
/// stopped short of the end. A turn source's tools already fit their text to
/// the call's allowance and say where to read on, so the text is never JSON.
/// Fails when the call to read on cannot be named.
pub fn render_source_result(
    read: &SourceResult,
    allowance: usize,
    citations: &HashMap<String, u32>,
    call: &CallView<'_>,
) -> Result<Rendered> {
    let allowance = allowance.max(MIN_RESULT_CHARS);
    let SourceResult { body, read_on } = read.clone();
    let line = read_on
        .map(|resume| call.handles().more(resume))
        .transpose()?
        .map(|name| call.read_on_line(&name));
    Ok(match (body, line) {
        (SourceBody::Text(text), None) => safe_truncate(&text, allowance).into(),
        (SourceBody::Text(text), Some(line)) => {
            let room = allowance.saturating_sub(line.chars().count() + 1);
            format!("{}\n{line}", safe_truncate(&text, room)).into()
        }
        (SourceBody::Passages(mut output), line) => {
            if let Some(line) = line {
                output.note = Some(match output.note {
                    Some(note) => format!("{note} {line}"),
                    None => line,
                });
            }
            render_source_passages(&output, allowance, citations)
        }
    })
}

/// The text of a tool result that a view of its own renders, when one does.
fn viewed(tool_name: &str, data: &Value, call: &CallView<'_>) -> Result<Option<String>> {
    match history_view::render(tool_name, data, call)? {
        Some(text) => Ok(Some(text)),
        None => library_views::render(tool_name, data, call),
    }
}

/// The line that names how to read the next page of a web search's results,
/// when there is one.
fn more_results_note(output: &WebSearchOutput, call: &CallView<'_>) -> Result<String> {
    if !output.has_more {
        return Ok(String::new());
    }
    let next = call.read_on(&[("page", json!(output.page + 1))])?;
    Ok(format!(
        "\n[More results are available. {}]",
        call.read_on_line(&next)
    ))
}

/// A turn source's passages, each under the turn's number for it as a library
/// result is, as many as fit, closed by the source's note.
fn render_source_passages(
    output: &SourcePassages,
    allowance: usize,
    citations: &HashMap<String, u32>,
) -> Rendered {
    let note = output
        .note
        .as_deref()
        .map_or_else(String::new, |note| format!("\n[{note}]"));
    let blocks: Vec<Block> = output
        .passages
        .iter()
        .map(|passage| {
            let number = citations.get(&passage.source.chunk_id);
            let label = number.map_or_else(|| "-".to_owned(), |number| marker(*number));
            Block::new(
                format!("{label} {}", passage.label),
                passage.source.content.trim().to_owned(),
                number.is_some(),
            )
        })
        .collect();
    if blocks.is_empty() {
        return note.trim_start().to_string().into();
    }
    let (mut rendered, _) = fit_labelled(
        &blocks,
        allowance.saturating_sub(note.chars().count()),
        "Search again more narrowly to see them.",
    );
    rendered.append(note.into());
    keep_labelled_note(rendered, allowance)
}

/// One result of a list: the heading line the app wrote, and the text under
/// it. A labelled block's text is one source's own text.
struct Block {
    text: String,
    heading_len: usize,
    labelled: bool,
}

impl Block {
    fn new(heading: String, body: String, labelled: bool) -> Self {
        Self {
            heading_len: heading.len(),
            text: format!("{heading}\n{body}"),
            labelled,
        }
    }

    fn plain(text: String) -> Self {
        Self {
            text,
            heading_len: 0,
            labelled: false,
        }
    }

    /// This block as a result of its own, with its passage when it is labelled.
    fn rendered(&self) -> Rendered {
        let mut rendered = Rendered::from(self.text.clone());
        let heading = self.text.get(..self.heading_len);
        if let (true, Some(heading)) = (self.labelled, heading) {
            rendered.passages.push(Passage {
                heading: heading.to_owned(),
                line: 0..self.heading_len,
                body: self.heading_len + 1..self.text.len(),
            });
        }
        rendered
    }
}

/// `blocks` joined by blank lines, as many from the front as fit `room`
/// characters, and how many that was. When some do not fit, a closing line
/// says how many were left out and `how_to_reach` says how to see them: the
/// count comes from the allowance, and the model is told so.
fn fit_blocks(blocks: &[String], room: usize, how_to_reach: &str) -> (String, usize) {
    let blocks: Vec<Block> = blocks.iter().cloned().map(Block::plain).collect();
    let (rendered, shown) = fit_labelled(&blocks, room, how_to_reach);
    (rendered.text, shown)
}

/// `fit_blocks` for blocks some of which are one labelled source's text: the
/// result says where each shown one's text is.
fn fit_labelled(blocks: &[Block], room: usize, how_to_reach: &str) -> (Rendered, usize) {
    let room_for_blocks = room.saturating_sub(OMISSION_NOTE_CHARS);
    let mut rendered = Rendered::default();
    let mut used = 0usize;
    let mut shown = 0usize;
    for block in blocks {
        let cost = block.text.chars().count() + if shown > 0 { 2 } else { 0 };
        let fits_whole_result = shown + 1 == blocks.len() && used + cost <= room;
        if used + cost > room_for_blocks && !fits_whole_result {
            break;
        }
        if shown > 0 {
            rendered.append("\n\n".to_owned().into());
        }
        rendered.append(block.rendered());
        used += cost;
        shown += 1;
    }
    if shown == 0 {
        if let Some(first) = blocks.first() {
            // Not even one whole result fits: show the start of the best one
            // rather than nothing, and say it was cut.
            rendered = first.rendered().cut(room_for_blocks);
            shown = 1;
            rendered.append(
                "\n[This result was cut to fit the model's context.]"
                    .to_owned()
                    .into(),
            );
        }
    }
    let left_out = blocks.len().saturating_sub(shown);
    if left_out > 0 {
        rendered.append(
            format!(
                "\n\n[{left_out} more result(s) did not fit in the room this result has in the model's context. {how_to_reach}]"
            )
            .into(),
        );
    }
    (rendered, shown)
}

/// `text` whole when it fits `allowance`, otherwise its start with a closing
/// line saying how much was shown. Never silent.
fn fit_text(text: &str, allowance: usize) -> String {
    let total = text.chars().count();
    if total <= allowance {
        return text.to_string();
    }
    let room = allowance.saturating_sub(OMISSION_NOTE_CHARS);
    let mut shown = safe_truncate(text, room);
    shown.push_str(&format!(
        "\n[Cut to fit the model's context: the first {room} of {total} characters are shown.]"
    ));
    keep_note(&shown, allowance)
}

/// `text` within `allowance`, cutting its body rather than the closing note
/// that says what was left out, so a result never loses the line telling the
/// model where the rest is.
fn keep_note(text: &str, allowance: usize) -> String {
    keep_labelled_note(text.to_owned().into(), allowance).text
}

/// `keep_note` for a result that knows where its labelled text is: the ranges
/// follow the cut.
fn keep_labelled_note(rendered: Rendered, allowance: usize) -> Rendered {
    if rendered.text.chars().count() <= allowance {
        return rendered;
    }
    let Some(at) = rendered.text.rfind("\n[") else {
        return rendered.cut(allowance);
    };
    let note = rendered.text.get(at..).unwrap_or_default().to_owned();
    let mut body = rendered;
    body.truncate_bytes(at);
    let mut kept = body.cut(allowance.saturating_sub(note.chars().count()));
    kept.append(note.into());
    kept
}

/// Room kept for a fetched page's title, URL and the line saying how much of
/// it is shown, so that the text is what gets cut and never the framing.
const FETCHED_PAGE_FRAMING_CHARS: usize = 400;

/// How many characters of `page`'s text fit a result of `max_chars`.
///
/// Shared with the tool loop, which records this figure so that a later request
/// for the same page can be given exactly the part that was left out.
pub(in crate::conversation::chat) fn fetched_page_text_room(max_chars: usize) -> usize {
    max_chars.saturating_sub(FETCHED_PAGE_FRAMING_CHARS)
}

/// Room kept around a document page for its template, title and the lines
/// saying which page it is and how to read on.
const DOCUMENT_PAGE_FRAMING_CHARS: usize = 600;

/// How many characters of a document page fit a result of `allowance`. The
/// tool loop sizes `get_document` pages to this, so a page is shown whole.
pub(in crate::conversation::chat) fn document_page_room(allowance: usize) -> usize {
    allowance.saturating_sub(DOCUMENT_PAGE_FRAMING_CHARS)
}

/// A fetched page as prose rather than escaped JSON, from character `offset`
/// on, as much as a result of `max_chars` holds. A longer page names the
/// offset the next part starts at.
fn render_fetched_page(
    page: &FetchUrlContentOutput,
    max_chars: usize,
    offset: usize,
    call: &CallView<'_>,
) -> Result<String> {
    let content = page.content.trim();
    let room = fetched_page_text_room(max_chars);
    let total = content.chars().count();
    let start = offset.min(total);
    let shown: String = content.chars().skip(start).take(room).collect();
    let end = start + shown.chars().count();
    let extent = if end == start && start < total {
        format!(
            "{} words, {total} characters; the model's context has no room left for this page's text — characters {start} to {total} are unread. {}",
            page.word_count,
            call.read_on_line(&call.read_on(&[("offset", json!(start))])?)
        )
    } else if start == 0 && end >= total {
        format!(
            "{} words — complete; this is the whole page",
            page.word_count
        )
    } else if end >= total {
        format!(
            "{} words, {total} characters; characters {start} to {total} are shown, the end of the page",
            page.word_count
        )
    } else if start == 0 {
        format!(
            "{} words, {total} characters; the first {end} characters are shown, as much as this result has room for. {}",
            page.word_count,
            call.read_on_line(&call.read_on(&[("offset", json!(end))])?)
        )
    } else {
        format!(
            "{} words, {total} characters; characters {start} to {end} are shown, as much as this result has room for. {}",
            page.word_count,
            call.read_on_line(&call.read_on(&[("offset", json!(end))])?)
        )
    };
    Ok(format!(
        "{}\nURL: {}\n({extent})\n\n{}",
        page.title.as_deref().unwrap_or("Untitled page"),
        page.url,
        shown
    ))
}

#[cfg(test)]
mod fetched_page_tests;

#[cfg(test)]
mod picture_tests;
