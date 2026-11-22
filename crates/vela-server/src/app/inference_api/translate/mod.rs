//! Pure wire translators: client JSON in, `LlmRequest` out, `LlmEvent` back to JSON frames.
//! No I/O and no async, so every rule is tested with plain values.

pub(crate) mod openai_chat;

/// One SSE `data:` payload. The stream ends with a `[DONE]` payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Frame {
    pub(crate) data: String,
}

/// Flags the client sent that shape the response, decided once at decode time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Options {
    pub(crate) stream: bool,
    pub(crate) include_usage: bool,
}
