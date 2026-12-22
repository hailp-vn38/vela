//! The event stream of one Inference API call. It holds the Gateway Model lease and a Background slot
//! until it ends (C1), cuts the call when the row's Request Limits pass (ADR 0132), and records the
//! call's usage exactly once, whether it succeeded, failed or was dropped (C2).

use super::usage::InferenceUsageLedger;
use crate::{
    providers::llm::{LlmError, LlmEvent, LlmEventStream, TokenUsage, watchdog::Watchdog},
    services::{
        llm_usage::{UsageOutcome, outcome_counts},
        provider::runtime::ResourceLease,
    },
    workers::ProviderCapacityPermit,
};
use futures_util::Stream;
use std::{
    future::Future,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    task::{Context, Poll},
};
use tokio::time::Sleep;

pub struct InferenceStream {
    // Fields drop in order: the upstream stream goes first, then the usage record, then the
    // Background slot and the lease.
    events: LlmEventStream,
    usage: UsageRecorder,
    tokens: Option<TokenUsage>,
    watchdog: Watchdog,
    timer: Pin<Box<Sleep>>,
    _permit: ProviderCapacityPermit,
    _lease: ResourceLease,
}

impl InferenceStream {
    pub(super) fn new(
        events: LlmEventStream,
        watchdog: Watchdog,
        lease: ResourceLease,
        permit: ProviderCapacityPermit,
        usage: UsageRecorder,
    ) -> Self {
        let timer = Box::pin(tokio::time::sleep_until(watchdog.deadline()));
        Self {
            events,
            usage,
            tokens: None,
            watchdog,
            timer,
            _permit: permit,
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
                this.watchdog.record_event();
                this.timer.as_mut().reset(this.watchdog.deadline());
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
            Poll::Pending => {
                if this.timer.as_mut().poll(cx).is_ready() {
                    this.usage.finish(UsageOutcome::Failed);
                    return Poll::Ready(Some(Err(LlmError::Timeout)));
                }
                Poll::Pending
            }
        }
    }
}

/// Records one call. Any call that never reached `finish` counts as failed when it is dropped.
pub(super) struct UsageRecorder {
    ledger: Arc<InferenceUsageLedger>,
    api_key_id: i64,
    model_id: String,
    /// Characters synthesized so far; stays zero for LLM calls.
    input_characters: Arc<AtomicUsize>,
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
            input_characters: Arc::default(),
            done: false,
        }
    }

    pub(super) fn input_characters(&self) -> Arc<AtomicUsize> {
        Arc::clone(&self.input_characters)
    }

    pub(super) fn finish(&mut self, outcome: UsageOutcome) {
        if !self.done {
            self.done = true;
            let mut counts = outcome_counts(outcome);
            counts.input_characters =
                i64::try_from(self.input_characters.load(Ordering::Acquire)).unwrap_or(i64::MAX);
            self.ledger.record(self.api_key_id, &self.model_id, counts);
        }
    }
}

impl Drop for UsageRecorder {
    fn drop(&mut self) {
        self.finish(UsageOutcome::Failed);
    }
}
