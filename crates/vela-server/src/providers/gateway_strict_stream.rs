//! End-of-stream guard for `gateway:` calls. Gateway calls run strict, so a stream that closes
//! before `Finished` means the upstream cut the answer. The guard turns that close into
//! `Transient`, so no caller reads a cut answer as complete.

use std::{
    pin::Pin,
    task::{Context, Poll},
};

use futures_util::Stream;
use llm_gateway::wire::{CallDetailSink, take_call_detail};

use crate::providers::llm::{LlmError, LlmEvent, LlmEventStream};

/// Wraps an upstream stream so that closing it before `Finished` yields `Err(Transient)`.
/// `detail` is the wire's sink for the upstream's own error text, which goes to the log only.
pub(crate) fn require_finished(events: LlmEventStream, detail: CallDetailSink) -> LlmEventStream {
    Box::pin(RequireFinished {
        events,
        detail,
        finished: false,
        done: false,
    })
}

struct RequireFinished {
    events: LlmEventStream,
    detail: CallDetailSink,
    finished: bool,
    done: bool,
}

impl Stream for RequireFinished {
    type Item = Result<LlmEvent, LlmError>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        if this.done {
            return Poll::Ready(None);
        }
        match this.events.as_mut().poll_next(cx) {
            Poll::Ready(Some(Ok(event))) => {
                this.finished |= matches!(event, LlmEvent::Finished);
                Poll::Ready(Some(Ok(event)))
            }
            Poll::Ready(Some(Err(error))) => {
                this.done = true;
                Poll::Ready(Some(Err(error)))
            }
            Poll::Ready(None) => {
                this.done = true;
                if this.finished {
                    return Poll::Ready(None);
                }
                let detail = take_call_detail(&this.detail).unwrap_or_default();
                tracing::warn!(
                    subsystem = "voice.llm",
                    event = "gateway_stream_truncated",
                    detail = detail.as_str(),
                    "LLM Gateway stream closed before the upstream finished"
                );
                Poll::Ready(Some(Err(LlmError::Transient)))
            }
            Poll::Pending => Poll::Pending,
        }
    }
}
