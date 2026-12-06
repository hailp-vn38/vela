//! Built-in deterministic ASR used when no ASR provider is configured.

use crate::services::task_flow::tools::media::types::{
    AsrTranscriptionRequest, TranscribedAudioPayload, TranscribedAudioSegment,
};

pub(crate) fn default_transcribe(request: &AsrTranscriptionRequest) -> TranscribedAudioPayload {
    let lang = request
        .language
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("vi")
        .to_string();
    let text = format!(
        "[wav_transcript: {}Hz, {}ch, {}bit, {}ms, lang={}]",
        request.header.sample_rate,
        request.header.channels,
        request.header.bits_per_sample,
        request.header.duration_ms,
        lang
    );
    let dur = request.header.duration_ms.max(1);
    TranscribedAudioPayload {
        text: text.clone(),
        language: Some(lang),
        duration_ms: request.header.duration_ms,
        sample_rate: request.header.sample_rate,
        channels: request.header.channels,
        provider_id: Some("builtin_wav_inspector".to_string()),
        model: Some("deterministic-wav-v1".to_string()),
        segments: vec![TranscribedAudioSegment {
            start_ms: 0,
            end_ms: dur,
            text,
        }],
    }
}
