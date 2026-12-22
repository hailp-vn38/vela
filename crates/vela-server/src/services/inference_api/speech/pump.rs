//! Synthesizes the sentences one after another and feeds the stream. Owns the provider lease until
//! the last worker has acknowledged its end.

use super::{SAMPLE_RATE_HZ, cut, stream::SpeechSink};
use crate::{
    audio::{DownlinkResampler, PcmF32Mono, float_to_i16},
    providers::{TtsSelection, llm::LlmError},
    services::{inference_api::InferenceError, provider::runtime::ResourceLease},
    workers::{TtsLease, TtsWorkerError, TtsWorkerEvent, TtsWorkerRuntime},
};
use std::{sync::Arc, time::Duration};
use tokio::time::Instant;

/// Longest one request may take, including the time the client does not read.
const MAX_TOTAL: Duration = Duration::from_secs(600);
/// Longest a later sentence waits for a slot. The first one does not wait at all.
const MAX_SLOT_WAIT: Duration = Duration::from_secs(30);
const SLOT_RETRY: Duration = Duration::from_millis(20);
const POLL_INTERVAL: Duration = Duration::from_millis(5);

pub(super) struct Pump {
    runtime: Arc<TtsWorkerRuntime>,
    selection: TtsSelection,
    sink: SpeechSink,
    deadline: Instant,
    resampler: DownlinkResampler,
    provider_rate_hz: Option<u32>,
    _lease: ResourceLease,
}

impl Pump {
    pub(super) fn new(
        runtime: Arc<TtsWorkerRuntime>,
        lease: ResourceLease,
        selection: TtsSelection,
        sink: SpeechSink,
    ) -> Self {
        Self {
            runtime,
            selection,
            sink,
            deadline: Instant::now() + MAX_TOTAL,
            resampler: DownlinkResampler::new_48k_to_24k(),
            provider_rate_hz: None,
            _lease: lease,
        }
    }

    pub(super) async fn run(mut self, segments: Vec<String>) {
        for (index, segment) in segments.into_iter().enumerate() {
            if let Err(cause) = self.speak_segment(segment, index == 0).await {
                self.sink.fail(cause);
                return;
            }
        }
        self.sink.finish();
    }

    async fn speak_segment(&mut self, segment: String, first: bool) -> Result<(), InferenceError> {
        tokio::select! {
            () = self.sink.room() => {}
            () = self.sink.cancelled.cancelled() => return Err(cut()),
            () = tokio::time::sleep_until(self.deadline) => return Err(timed_out()),
        }
        let lease = self.start(&segment, first).await?;
        self.sink.count_characters(&segment);
        self.drain(lease).await
    }

    async fn start(&self, segment: &str, first: bool) -> Result<TtsLease, InferenceError> {
        let give_up = self.deadline.min(Instant::now() + MAX_SLOT_WAIT);
        loop {
            match self
                .runtime
                .start_background(segment.to_owned(), self.selection.clone())
            {
                Ok(lease) => return Ok(lease),
                Err(TtsWorkerError::Capacity) if first || Instant::now() >= give_up => {
                    return Err(InferenceError::RateLimited {
                        retry_after_secs: None,
                    });
                }
                Err(TtsWorkerError::Capacity) => {}
                Err(_) => return Err(InferenceError::Unavailable),
            }
            tokio::select! {
                () = tokio::time::sleep(SLOT_RETRY) => {}
                () = self.sink.cancelled.cancelled() => return Err(cut()),
            }
        }
    }

    /// Reads one sentence to its terminal event. A slot is only released by polling, so a
    /// cancelled or failed sentence is still read until the worker acknowledges its end.
    async fn drain(&mut self, lease: TtsLease) -> Result<(), InferenceError> {
        let mut failure = None;
        loop {
            if failure.is_none() {
                if self.sink.cancelled.is_cancelled() {
                    failure = Some(cut());
                } else if Instant::now() >= self.deadline {
                    failure = Some(timed_out());
                }
                if failure.is_some() {
                    let _ = self.runtime.cancel(lease);
                }
            }
            match self.runtime.poll(lease) {
                Ok(Some(TtsWorkerEvent::Pcm(pcm))) => {
                    if failure.is_none()
                        && let Err(cause) = self.forward(&pcm)
                    {
                        failure = Some(cause);
                        let _ = self.runtime.cancel(lease);
                    }
                }
                Ok(Some(TtsWorkerEvent::Finished)) => return failure.map_or(Ok(()), Err),
                // The runtime has cancelled the worker itself; its end is still to come.
                Ok(Some(TtsWorkerEvent::TimedOut)) => {
                    failure.get_or_insert(timed_out());
                }
                Ok(Some(
                    TtsWorkerEvent::Failed(_)
                    | TtsWorkerEvent::Cancelled
                    | TtsWorkerEvent::CleanupTimedOut,
                ))
                | Err(_) => return Err(failure.unwrap_or_else(cut)),
                Ok(None) => tokio::time::sleep(POLL_INTERVAL).await,
            }
        }
    }

    /// Converts provider PCM to 24 kHz. One resampler serves the whole request, so its filter is
    /// not reset between chunks.
    fn forward(&mut self, pcm: &PcmF32Mono) -> Result<(), InferenceError> {
        let rate = pcm.sample_rate_hz();
        if *self.provider_rate_hz.get_or_insert(rate) != rate
            || pcm.samples().iter().any(|sample| !sample.is_finite())
        {
            return Err(cut());
        }
        let samples: Vec<i16> = match rate {
            48_000 => self
                .resampler
                .process(pcm.samples())
                .map_err(|_| cut())?
                .into_iter()
                .map(float_to_i16)
                .collect(),
            SAMPLE_RATE_HZ => pcm.samples().iter().copied().map(float_to_i16).collect(),
            _ => return Err(cut()),
        };
        if !samples.is_empty() {
            self.sink.send(samples);
        }
        Ok(())
    }
}

fn timed_out() -> InferenceError {
    InferenceError::Upstream(LlmError::Timeout)
}
