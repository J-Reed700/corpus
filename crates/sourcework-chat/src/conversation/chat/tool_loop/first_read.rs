//! The turn's first read: its best passages alone, before any round. It
//! answers the question or it changes nothing, and the rounds then run on the
//! whole request as if it had not been asked.

use super::final_round::LastRound;
use super::generation::{self, Generation};
use super::limits;
use super::reply::{self, Ending, Reply};
use super::run::LoopRun;
use super::written_calls::WrittenCalls;
use super::{elapsed_ms, round_result_line};
use sourcework_core::application::ports::llm_port::{CompletionInput, CompletionResponse};
use sourcework_core::shared::error::Result;
use std::time::Instant;
use tracing::{info, warn};

/// What the model replies when the passages of a first read do not answer the
/// question. A set word, because an answer that only says something is missing
/// cannot be told from one that is right to say so.
pub(in crate::conversation::chat) const READ_ON: &str = "READ_ON";

impl<'a> LoopRun<'a> {
    /// The answer, when `input` was enough for one. `None` leaves the
    /// conversation, the tools and the bubble as they were.
    pub(super) async fn read_first(
        &mut self,
        input: Vec<CompletionInput>,
    ) -> Result<Option<Reply>> {
        let ending = Ending {
            last_round: None,
            answer_only: None,
        };
        self.prepare_request(ending.last_round);
        let written_calls = self
            .tools
            .filter(|tools| !tools.is_empty())
            .map_or(WrittenCalls::Shown, WrittenCalls::Run);
        let started = Instant::now();
        let whole = std::mem::replace(self.conversation.transcript_mut(), input);
        self.emitter.hold_back(READ_ON);
        let generated = generation::generate(
            self.llm.as_ref(),
            &mut self.conversation,
            self.emitter,
            self.recorder,
            self.cancel,
            Some(self.clock),
            "Reading the closest passages",
            written_calls,
        )
        .await;
        *self.conversation.transcript_mut() = whole;
        self.timings.llm_stream_ms = self
            .timings
            .llm_stream_ms
            .saturating_add(elapsed_ms(started));
        let Generation { response, step } = match generated {
            Ok(generation) => generation,
            Err(error) if limits::ran_out(self.clock, self.cancel) => {
                warn!(%error, "The turn ran out of time on its first read; answering from everything it found");
                self.emitter.reset_retry()?;
                self.forced = Some(LastRound::OutOfTime);
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
        if !answers(&response) {
            info!(
                conversation_id = self.conv_id,
                input_tokens = response.input_tokens,
                tool_calls = response.tool_calls.len(),
                elapsed_ms = elapsed_ms(started),
                "The closest passages were not enough; reading everything found"
            );
            step.done(Some("needs the rest of what was found".into()));
            self.emitter.reset_retry()?;
            return Ok(None);
        }
        // Settled against a transcript of its own: no round follows an answer.
        let reply = reply::settle(
            response,
            ending,
            &mut Vec::new(),
            self.emitter,
            self.conv_id,
        )?;
        step.done(Some(round_result_line(&reply.text, 0)));
        self.timings.iterations = 1;
        Ok(Some(reply))
    }
}

/// Whether the reply is the answer. A call for a tool is not: it is what the
/// model does when the passages fall short, and the ones not shown may hold
/// what it would look for.
fn answers(response: &CompletionResponse) -> bool {
    response.tool_calls.is_empty()
        && !response.text.trim().is_empty()
        && !response.text.contains(READ_ON)
}
