//! The channel between the pump and the HTTP body. The pump never blocks on a slow client while it
//! holds a worker; it asks for room before it starts the next sentence instead.

use super::{SAMPLE_RATE_HZ, cut};
use crate::services::{
    inference_api::{InferenceError, stream::UsageRecorder},
    llm_usage::UsageOutcome,
};
use futures_util::Stream;
use std::{
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    task::{Context, Poll, ready},
};
use tokio::sync::{Notify, mpsc};
use tokio_util::sync::{CancellationToken, DropGuard};

/// Unread audio above which no new sentence starts: 5 seconds.
const HIGH_WATER_SAMPLES: usize = 5 * SAMPLE_RATE_HZ as usize;

enum Message {
    Audio(Vec<i16>),
    /// Every sentence was synthesized. A channel that closes without it was cut.
    Finished,
    Failed(InferenceError),
}

#[derive(Default)]
struct Buffered {
    samples: AtomicUsize,
    drained: Notify,
}

/// PCM mono 24 kHz in order. `None` means the audio is complete; `Err` means it was cut.
pub struct SpeechStream {
    items: mpsc::UnboundedReceiver<Message>,
    first: Option<Vec<i16>>,
    ended: bool,
    buffered: Arc<Buffered>,
    usage: UsageRecorder,
    _cancel_on_drop: DropGuard,
}

/// The pump's end.
pub(super) struct SpeechSink {
    items: mpsc::UnboundedSender<Message>,
    buffered: Arc<Buffered>,
    characters: Arc<AtomicUsize>,
    pub(super) cancelled: CancellationToken,
}

pub(super) fn channel(
    usage: UsageRecorder,
    cancelled: CancellationToken,
) -> (SpeechStream, SpeechSink) {
    let (sender, receiver) = mpsc::unbounded_channel();
    let buffered = Arc::new(Buffered::default());
    let sink = SpeechSink {
        items: sender,
        buffered: Arc::clone(&buffered),
        characters: usage.input_characters(),
        cancelled: cancelled.clone(),
    };
    let stream = SpeechStream {
        items: receiver,
        first: None,
        ended: false,
        buffered,
        usage,
        _cancel_on_drop: cancelled.drop_guard(),
    };
    (stream, sink)
}

impl SpeechStream {
    /// Waits for the first audio and keeps it for the reader. Ending without any audio is a
    /// failure, not an empty file.
    pub(super) async fn wait_for_audio(&mut self) -> Result<(), InferenceError> {
        match self.items.recv().await {
            Some(Message::Audio(pcm)) => {
                self.first = Some(pcm);
                Ok(())
            }
            Some(Message::Failed(cause)) => Err(cause),
            Some(Message::Finished) | None => Err(cut()),
        }
    }
}

impl Stream for SpeechStream {
    type Item = Result<Vec<i16>, InferenceError>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        if this.ended {
            return Poll::Ready(None);
        }
        let message = match this.first.take() {
            Some(pcm) => Some(Message::Audio(pcm)),
            None => ready!(this.items.poll_recv(cx)),
        };
        Poll::Ready(match message {
            Some(Message::Audio(pcm)) => {
                this.buffered.samples.fetch_sub(pcm.len(), Ordering::AcqRel);
                this.buffered.drained.notify_one();
                Some(Ok(pcm))
            }
            Some(Message::Finished) => {
                this.ended = true;
                // Speech has no token counts to be missing.
                this.usage.finish(UsageOutcome::Unmetered);
                None
            }
            Some(Message::Failed(cause)) => {
                this.ended = true;
                this.usage.finish(UsageOutcome::Failed);
                Some(Err(cause))
            }
            None => {
                this.ended = true;
                this.usage.finish(UsageOutcome::Failed);
                Some(Err(cut()))
            }
        })
    }
}

impl SpeechSink {
    /// Returns once the client has read enough for another sentence to start.
    pub(super) async fn room(&self) {
        while self.buffered.samples.load(Ordering::Acquire) >= HIGH_WATER_SAMPLES {
            self.buffered.drained.notified().await;
        }
    }

    pub(super) fn send(&self, pcm: Vec<i16>) {
        self.buffered.samples.fetch_add(pcm.len(), Ordering::AcqRel);
        // A closed channel means the client left; `cancelled` reports that.
        let _ = self.items.send(Message::Audio(pcm));
    }

    pub(super) fn fail(&self, cause: InferenceError) {
        let _ = self.items.send(Message::Failed(cause));
    }

    pub(super) fn finish(&self) {
        let _ = self.items.send(Message::Finished);
    }

    /// Counts the characters of a sentence whose synthesis started.
    pub(super) fn count_characters(&self, segment: &str) {
        self.characters
            .fetch_add(segment.chars().count(), Ordering::AcqRel);
    }
}
