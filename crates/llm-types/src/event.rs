use std::pin::Pin;

use futures_util::Stream;

use crate::error::LlmError;
use crate::request::ToolCall;

pub type LlmEventStream = Pin<Box<dyn Stream<Item = Result<LlmEvent, LlmError>> + Send>>;

#[derive(Clone, Debug, PartialEq)]
pub enum LlmEvent {
    Activity,
    TextDelta(String),
    ToolCall(ToolCall),
    /// Token counts reported by the upstream, emitted at most once before `Finished`.
    /// If this event is absent, usage is unknown; it must not be interpreted as zero.
    Usage(TokenUsage),
    Finished,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_input_tokens: Option<u64>,
    pub reasoning_tokens: Option<u64>,
}
