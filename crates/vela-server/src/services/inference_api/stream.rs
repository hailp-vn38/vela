//! The event stream of one Inference API call. It holds the Pool Model lease until it ends (C1)
//! and records the call's usage exactly once, whether it succeeded, failed or was dropped (C2).

use super::usage::InferenceUsageLedger;
use crate::{
    providers::llm::{LlmError, LlmEvent, LlmEventStream, TokenUsage},
    services::{llm_usage::UsageOutcome, provider::runtime::ResourceLease},
};
use futures_util::Stream;
use std::{
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
};

pub struct InferenceStream {
    // Fields drop in order: the upstream stream goes first, then the usage record, then the lease.
    events: LlmEventStream,
    usage: UsageRecorder,
    tokens: Option<TokenUsage>,
    _lease: ResourceLease,
}

impl InferenceStream {
    pub(super) fn new(events: LlmEventStream, lease: ResourceLease, usage: UsageRecorder) -> Self {
        Self {
            events,
            usage,
            tokens: None,
            _lease: lease,
        }
    }
}

impl Stream for InferenceStream {
    type Item = Result<LlmEvent, LlmError>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        match this.events.as_mut().poll_next(cx) {
            Poll::Ready(Some(Ok(event))) => {
                match &event {
                    LlmEvent::Usage(usage) => this.tokens = Some(usage.clone()),
                    LlmEvent::Finished => {
                        this.usage.finish(UsageOutcome::Success(this.tokens.take()))
                    }
                    _ => {}
                }
                Poll::Ready(Some(Ok(event)))
            }
            Poll::Ready(Some(Err(error))) => {
                this.usage.finish(UsageOutcome::Failed);
                Poll::Ready(Some(Err(error)))
            }
            Poll::Ready(None) => {
                this.usage.finish(UsageOutcome::Failed);
                Poll::Ready(None)
            }
            Poll::Pending => Poll::Pending,
        }
    }
}

/// Records one call. Any call that never reached `finish` counts as failed when it is dropped.
pub(super) struct UsageRecorder {
    ledger: Arc<InferenceUsageLedger>,
    api_key_id: i64,
    model_id: String,
    done: bool,
}

impl UsageRecorder {
    pub(super) fn new(
        ledger: Arc<InferenceUsageLedger>,
        api_key_id: i64,
        model_id: String,
    ) -> Self {
        Self {
            ledger,
            api_key_id,
            model_id,
            done: false,
        }
    }

    pub(super) fn finish(&mut self, outcome: UsageOutcome) {
        if !self.done {
            self.done = true;
            self.ledger.record(self.api_key_id, &self.model_id, outcome);
        }
    }
}

impl Drop for UsageRecorder {
    fn drop(&mut self) {
        self.finish(UsageOutcome::Failed);
    }
}
