use std::{
    collections::VecDeque,
    sync::Arc,
    time::{Duration, Instant},
};

use crate::config::SpeechOutputConfig;

use crate::{
    audio::{CanonicalDownlinkPipeline, MAX_DOWNLINK_OPUS_PACKET_BYTES, PcmF32Mono},
    providers::TtsProvider,
    session::metrics::{VoiceAdmissionEvent, VoiceAdmissionOutcome},
    workers::{
        TtsLease, TtsStreamId, TtsStreamStart, TtsStreamStartPoll, TtsStreamStartWait,
        TtsWorkerEvent, TtsWorkerRuntime,
    },
};

const PACED_FRAME_DURATION: Duration = Duration::from_millis(60);
const PREBUFFER_PACKETS: usize = 5;
const MAX_BUFFERED_PACKETS: usize = 32;
/// 720 ms: enough to cover the first chunk of the next segment on the supported TTS models.
const MIN_START_PACKETS: usize = 12;

mod text;

use crate::sentence_segmenter::SentenceSegmenter;
use text::{JsonFilter, sanitize_tts_text};

/// The actor observes these events; this module never owns a WebSocket sender.
pub enum SpeechOutputEvent {
    SegmentReady { text: String },
    Started,
    AudioPacket(Vec<u8>),
    Drained,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeechOutputError {
    Backpressure,
    Synthesis,
}

/// Owns synthesis, canonical conversion, Opus encoding, and audio pacing for one turn.
pub struct SpeechOutput {
    tts: Arc<dyn TtsProvider>,
    tts_runtime: Option<Arc<TtsWorkerRuntime>>,
    tts_stream: Option<TtsStreamId>,
    active_worker: Option<TtsLease>,
    /// Bound on the first segment's Admission Wait; zero keeps ADR-0009 fail-fast (W6).
    voice_admission_wait: Duration,
    start_wait: Option<Box<TtsStreamStartWait>>,
    /// Handoff for actor-owned admission logs and metrics.
    admission_events: VecDeque<VoiceAdmissionEvent>,
    downlink_pipeline: CanonicalDownlinkPipeline,
    pending: VecDeque<SpeechSegment>,
    packets: VecDeque<Vec<u8>>,
    segment_packets: VecDeque<Vec<u8>>,
    segment_packet_limit: Option<usize>,
    packets_sent: usize,
    finish_input: bool,
    started: bool,
    playback_origin: Option<Instant>,
    audio_starved_at: Option<Instant>,
    playback_end_deadline: Option<Instant>,
    json_filter: JsonFilter,
    direct_text: bool,
    segmenter: SentenceSegmenter,
    pending_filtered_text: String,
    finish_requested: bool,
    max_pending: usize,
    /// First-segment synthesis ahead of a decision to speak: nothing leaves until `release_hold`.
    held: bool,
    held_error: Option<SpeechOutputError>,
    /// No capacity while held: the segment stays pending and starts again after the release.
    held_start_refused: bool,
    held_announcement: Option<String>,
    segments_finished: usize,
}

struct SpeechSegment {
    display_text: String,
    tts_text: String,
    announced: bool,
}

mod pacing;
mod pipeline;
#[cfg(test)]
mod tests;

impl SpeechOutput {
    pub(crate) fn take_admission_events(
        &mut self,
    ) -> std::collections::vec_deque::Drain<'_, VoiceAdmissionEvent> {
        self.admission_events.drain(..)
    }

    pub(crate) fn has_pending_capacity(&self) -> bool {
        self.pending.len() < self.max_pending && self.pending_filtered_text.is_empty()
    }

    pub fn with_config(
        tts: Arc<dyn TtsProvider>,
        config: SpeechOutputConfig,
    ) -> Result<Self, crate::audio::AudioError> {
        let max_pending = config.pending_segments;
        let segment_packet_limit = tts.segment_prebuffer_limit().map(|duration| {
            duration
                .as_millis()
                .div_ceil(PACED_FRAME_DURATION.as_millis()) as usize
                + 1
        });
        Ok(Self {
            tts,
            tts_runtime: None,
            tts_stream: None,
            active_worker: None,
            voice_admission_wait: Duration::ZERO,
            start_wait: None,
            admission_events: VecDeque::new(),
            downlink_pipeline: CanonicalDownlinkPipeline::new(MAX_DOWNLINK_OPUS_PACKET_BYTES)?,
            pending: VecDeque::new(),
            packets: VecDeque::new(),
            segment_packets: VecDeque::new(),
            segment_packet_limit,
            packets_sent: 0,
            finish_input: false,
            started: false,
            playback_origin: None,
            audio_starved_at: None,
            playback_end_deadline: None,
            json_filter: JsonFilter::default(),
            direct_text: false,
            segmenter: SentenceSegmenter::new(config),
            pending_filtered_text: String::new(),
            finish_requested: false,
            max_pending,
            held: false,
            held_error: None,
            held_start_refused: false,
            held_announcement: None,
            segments_finished: 0,
        })
    }

    /// Synthesizes the first segment of what follows without announcing or playing it. `cancel`
    /// drops it; `release_hold` lets it out.
    pub(crate) fn hold(&mut self) {
        self.held = true;
    }

    pub(crate) fn release_hold(&mut self) {
        self.held = false;
        self.held_start_refused = false;
    }

    /// Audio is encoded and waiting, or already on its way.
    pub(crate) fn has_audio(&self) -> bool {
        self.started || !self.packets.is_empty() || !self.segment_packets.is_empty()
    }

    /// Plays PCM the server made itself, without the TTS provider.
    pub(crate) fn play_pcm(&mut self, pcm: PcmF32Mono) -> Result<(), SpeechOutputError> {
        self.push_provider_pcm(pcm)?;
        self.finish_segment();
        self.finish_input = true;
        Ok(())
    }

    pub fn with_worker(
        tts: Arc<dyn TtsProvider>,
        runtime: Arc<TtsWorkerRuntime>,
        config: SpeechOutputConfig,
    ) -> Result<Self, crate::audio::AudioError> {
        let mut output = Self::with_config(tts, config)?;
        output.tts_stream = Some(runtime.begin_stream());
        output.tts_runtime = Some(runtime);
        Ok(output)
    }

    pub(crate) fn set_voice_admission_wait(&mut self, wait: Option<Duration>) {
        self.voice_admission_wait = wait.unwrap_or_default();
    }

    /// Releases the worker stream this output holds, for an owner that replaces it wholesale.
    ///
    /// `cancel` deliberately reopens a stream for the next turn; a replaced output has no next
    /// turn on that runtime, so its stream must be closed or the runtime registry grows per switch.
    pub fn release(&mut self) {
        if let (Some(runtime), Some(stream)) = (&self.tts_runtime, self.tts_stream.take()) {
            runtime.close_stream(stream);
        }
    }
}

/// The output owns its worker stream: dropping it closes the stream however the owner ends.
///
/// `cancel` reopens a stream for the next turn, and a Voice Session's actor cancels on drop, so
/// without this every ended session would leave a stream registered on the shared TTS runtime and
/// the pool could never unload.
impl Drop for SpeechOutput {
    fn drop(&mut self) {
        self.release();
    }
}

impl SpeechOutput {
    /// Accepts LLM text incrementally. Every completed segment is admitted atomically.
    pub fn push_delta(&mut self, text: &str) -> Result<(), SpeechOutputError> {
        let text = self.json_filter.push(text);
        self.pending_filtered_text.push_str(&text);
        self.advance_filtered_text()
    }

    /// Caller-supplied text bypasses model-artifact filtering and punctuation rewriting.
    pub fn push_direct_delta(&mut self, text: &str) -> Result<(), SpeechOutputError> {
        if !self.direct_text {
            self.json_filter.reset();
        }
        self.direct_text = true;
        self.pending_filtered_text.push_str(text);
        self.advance_filtered_text()
    }

    pub fn finish_input(&mut self) -> Result<(), SpeechOutputError> {
        self.pending_filtered_text
            .push_str(&self.json_filter.finish());
        self.finish_requested = true;
        self.advance_filtered_text()?;
        Ok(())
    }

    fn advance_filtered_text(&mut self) -> Result<(), SpeechOutputError> {
        let text = std::mem::take(&mut self.pending_filtered_text);
        for (offset, ch) in text.char_indices() {
            if self.pending.len() >= self.max_pending {
                self.pending_filtered_text.push_str(&text[offset..]);
                return Ok(());
            }
            for segment in self.segmenter.push(ch.encode_utf8(&mut [0; 4])) {
                self.enqueue(segment)?;
            }
        }
        if self.finish_requested && self.pending.len() < self.max_pending {
            if let Some(segment) = self.segmenter.finish() {
                self.enqueue(segment)?;
            }
            if !self.started
                && self.pending.is_empty()
                && self.active_worker.is_none()
                && self.packets.is_empty()
            {
                return Err(SpeechOutputError::Synthesis);
            }
            self.finish_input = true;
        }
        Ok(())
    }
}
