//! The answer bubble's stream: every event tagged with the turn it belongs to.

use super::super::{ChatEventSink, ChatStreamEventDto};
use sourcework_core::application::services::model_contract::kept::TurnNames;
use sourcework_core::application::services::model_contract::reply::{
    self, Markers, Piece, Splitter,
};
use sourcework_core::application::services::model_contract::shown::Kind;
use sourcework_core::application::services::tool_handles::{picture_line, Picture};
use sourcework_core::shared::error::Result;
use std::borrow::Cow;
use std::sync::{Arc, Mutex, PoisonError};
use tracing::warn;

#[cfg(test)]
mod tests;

/// Emits `llm-stream` events tagged with their conversation and turn.
/// `llm-stream` is one global channel with several producers (this loop and
/// the QA service), so each consumer keeps only the events addressed to it.
pub(super) struct StreamEmitter<'a> {
    sink: &'a ChatEventSink,
    conversation_id: String,
    request_id: String,
    /// Whether a terminal `done` has been emitted for this turn.
    done_sent: bool,
    names: Arc<TurnNames>,
    markers: Markers,
    /// Splits the reply text of the generation round in progress into text and references.
    round: Mutex<Splitter>,
    /// Reply text emitted so far (with markers preserved), so a user stop keeps partial tokens.
    written: Mutex<String>,
    /// A word a reply may consist of that is meant for the app: the reply is
    /// held while it could still be that word.
    held: Mutex<Option<HoldState>>,
}

/// Active scoped hold for a sentinel word such as `READ_ON`.
struct HoldState {
    word: &'static str,
    /// Buffered opening of the current attempt while it might still be `word`,
    /// or `None` once the attempt has moved past `word` and started streaming.
    buffer: Option<String>,
}

/// Clears a [`StreamEmitter::hold_back`] scope on every exit path, including
/// timeouts, cancellations, and errors.
pub(super) struct HoldGuard<'e, 'a> {
    emitter: &'e StreamEmitter<'a>,
}

impl Drop for HoldGuard<'_, '_> {
    fn drop(&mut self) {
        self.emitter.clear_hold();
    }
}

/// Markdown or quote wrappers a model may place around a sentinel word.
fn is_wrapper_char(ch: char) -> bool {
    matches!(ch, '`' | '*' | '"' | '\'')
}

fn is_sentinel_trailer(after: &str) -> bool {
    after
        .chars()
        .all(|ch| ch.is_whitespace() || is_wrapper_char(ch) || matches!(ch, '.' | '!'))
}

/// Whether `text` could still turn out to be only `word` (optionally wrapped
/// in whitespace, markdown emphasis/backticks, or terminal punctuation).
fn could_be_held_word(text: &str, word: &str) -> bool {
    let rest = text.trim_start().trim_start_matches(is_wrapper_char);
    if rest.is_empty() || word.starts_with(rest) {
        return true;
    }
    rest.strip_prefix(word).is_some_and(is_sentinel_trailer)
}

/// Whether completed `text` is only `word` (with optional wrappers/punctuation),
/// never matching longer identifiers like `READ_ONLY` or prose starting with `word`.
fn is_held_word(text: &str, word: &str) -> bool {
    let rest = text.trim_start().trim_start_matches(is_wrapper_char);
    rest.strip_prefix(word).is_some_and(is_sentinel_trailer)
}

impl<'a> StreamEmitter<'a> {
    pub(super) fn new(
        sink: &'a ChatEventSink,
        conversation_id: &str,
        request_id: &str,
        names: Arc<TurnNames>,
        markers: Markers,
    ) -> Self {
        Self {
            sink,
            conversation_id: conversation_id.to_string(),
            request_id: request_id.to_string(),
            done_sent: false,
            names,
            round: Mutex::new(Splitter::new(markers.clone())),
            markers,
            written: Mutex::new(String::new()),
            held: Mutex::new(None),
        }
    }

    /// Emit reply text: its text as `content` events and each marker that
    /// resolves as one `reference` event, in reply order.
    pub(super) fn content(&self, chunk: &str) -> Result<()> {
        match self.past_held_word(chunk) {
            Some(text) => self.show(&text),
            None => Ok(()),
        }
    }

    /// Keeps a reply that consists of `word` out of the bubble until the
    /// returned guard is dropped. Provider-level retries inside the guard
    /// automatically re-arm the hold.
    #[must_use]
    pub(super) fn hold_back(&self, word: &'static str) -> HoldGuard<'_, 'a> {
        *self.held.lock().unwrap_or_else(PoisonError::into_inner) = Some(HoldState {
            word,
            buffer: Some(String::new()),
        });
        HoldGuard { emitter: self }
    }

    fn clear_hold(&self) {
        *self.held.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// `chunk` as it may be shown, with whatever was held before it; `None`
    /// while the reply may still be the word held back.
    fn past_held_word<'t>(&self, chunk: &'t str) -> Option<Cow<'t, str>> {
        let mut slot = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(state) = slot.as_mut() else {
            return Some(Cow::Borrowed(chunk));
        };
        let Some(buffer) = state.buffer.as_mut() else {
            return Some(Cow::Borrowed(chunk));
        };
        buffer.push_str(chunk);
        if could_be_held_word(buffer, state.word) {
            return None;
        }
        state.buffer.take().map(Cow::Owned)
    }

    fn show(&self, chunk: &str) -> Result<()> {
        let pieces = self.names.with(|scope| {
            self.round
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(scope, chunk)
        });
        self.send(pieces)
    }

    /// Ends the round in progress: what the splitter still holds is text from here on,
    /// and the next text starts a new round.
    pub(super) fn flush(&self) -> Result<()> {
        self.flush_inner(false)
    }

    /// Ends a cancelled round in progress, discarding any buffered prefix that
    /// could still be the held sentinel word (such as `"READ"` of `"READ_ON"`).
    pub(super) fn flush_cancelled(&self) -> Result<()> {
        self.flush_inner(true)
    }

    fn flush_inner(&self, cancelled: bool) -> Result<()> {
        let held = {
            let mut slot = self.held.lock().unwrap_or_else(PoisonError::into_inner);
            slot.as_mut().and_then(|state| {
                let text = state.buffer.take()?;
                let suppress = text.is_empty()
                    || if cancelled {
                        could_be_held_word(&text, state.word)
                    } else {
                        is_held_word(&text, state.word)
                    };
                (!suppress).then_some(text)
            })
        };
        if let Some(held) = held {
            self.show(&held)?;
        }
        let ended = std::mem::replace(
            &mut *self.round.lock().unwrap_or_else(PoisonError::into_inner),
            Splitter::new(self.markers.clone()),
        );
        let pieces = self.names.with(|scope| ended.finish(scope));
        self.send(pieces)
    }

    /// Discards the partial output streamed during a failed attempt so a
    /// provider-level retry starts with a clean bubble and clean `written`
    /// buffer, honoring `LLMPort::complete_with_retry_progress`'s reset contract.
    pub(super) fn reset_retry(&self) -> Result<()> {
        if let Some(state) = self
            .held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
        {
            state.buffer = Some(String::new());
        }
        *self.round.lock().unwrap_or_else(PoisonError::into_inner) =
            Splitter::new(self.markers.clone());
        let had_written = {
            let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
            let non_empty = !written.is_empty();
            written.clear();
            non_empty
        };
        if had_written {
            self.emit(ChatStreamEventDto {
                status: Some("retry_reset".to_owned()),
                ..ChatStreamEventDto::new(&self.conversation_id, &self.request_id)
            })?;
        }
        Ok(())
    }

    /// Discards pre-tool filler from a tool-calling round so stopping during
    /// tool execution or a later round does not save it as the answer.
    pub(super) fn discard_round_partial(&self) {
        if let Err(error) = self.flush() {
            warn!(error = %error, "Failed to flush tool round before discarding partial text");
        }
        self.written
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    fn send(&self, pieces: Vec<Piece>) -> Result<()> {
        for piece in pieces {
            let event = ChatStreamEventDto::new(&self.conversation_id, &self.request_id);
            let (written_part, dto) = match piece {
                Piece::Text(text) => (
                    text.clone(),
                    ChatStreamEventDto {
                        content: Some(text),
                        ..event
                    },
                ),
                Piece::Reference(reference) if reference.prefix == Picture::PREFIX => {
                    let line = picture_line(&reference, &self.request_id)
                        .unwrap_or_else(|| reply::written(&[Piece::Reference(reference)]));
                    (
                        line.clone(),
                        ChatStreamEventDto {
                            content: Some(line),
                            ..event
                        },
                    )
                }
                Piece::Reference(reference) => {
                    let marker = reply::written(&[Piece::Reference(reference.clone())]);
                    (
                        marker,
                        ChatStreamEventDto {
                            reference: Some(super::super::reply_text::wire(&reference)),
                            ..event
                        },
                    )
                }
            };
            self.written
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push_str(&written_part);
            self.emit(dto)?;
        }
        Ok(())
    }

    /// Ends a cancelled turn's stream once and returns any non-whitespace partial
    /// reply already written to the bubble.
    pub(super) fn finish_cancelled(&mut self) -> Option<String> {
        if !self.done_sent {
            if let Err(e) = self.flush_cancelled() {
                warn!(error = %e, "Failed to flush cancelled reply");
            }
            self.done_sent = true;
            if let Err(e) = self.emit(ChatStreamEventDto {
                done: true,
                status: Some("cancelled".to_owned()),
                ..ChatStreamEventDto::new(&self.conversation_id, &self.request_id)
            }) {
                warn!(error = %e, "Failed to emit stream cancellation");
            }
        }
        let written =
            std::mem::take(&mut *self.written.lock().unwrap_or_else(PoisonError::into_inner));
        (!written.trim().is_empty()).then_some(written)
    }

    /// Emit the terminal event. Idempotent, so belt-and-braces calls on
    /// several exit paths cannot produce duplicates.
    pub(super) fn done(&mut self) {
        if self.done_sent {
            return;
        }
        if let Err(e) = self.flush() {
            warn!(error = %e, "Failed to emit the end of the reply");
        }
        self.done_sent = true;
        if let Err(e) = self.emit(ChatStreamEventDto {
            done: true,
            ..ChatStreamEventDto::new(&self.conversation_id, &self.request_id)
        }) {
            warn!(error = %e, "Failed to emit stream completion");
        }
    }

    fn emit(&self, payload: ChatStreamEventDto) -> Result<()> {
        (self.sink)(payload)
    }
}

impl Drop for StreamEmitter<'_> {
    /// Guarantee a terminal event on **every** exit path, including the error
    /// returns scattered through the tool loop. Without this the UI stays
    /// stuck "generating" unless the outer invoke happens to reject.
    fn drop(&mut self) {
        self.done();
    }
}
