//! Pieces shared by the Kokoro Vietnamese adapters: the character tokenizer, the ONNX session
//! builder, and bounded PCM delivery of a complete waveform.

use std::{
    collections::HashMap,
    fs,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

use ort::session::Session;

use serde::Deserialize;

use crate::{
    audio::PcmF32Mono,
    providers::{tts::TtsError, vad::initialize_ort},
};

pub(in crate::providers::tts) const KOKORO_SAMPLE_RATE_HZ: u32 = 24_000;
const PCM_CHUNK_DURATION_MS: usize = 60;
pub(in crate::providers::tts) const PCM_CHUNK_SAMPLES: usize =
    KOKORO_SAMPLE_RATE_HZ as usize * PCM_CHUNK_DURATION_MS / 1_000;

#[derive(Clone)]
pub(in crate::providers::tts) struct Tokenizer {
    vocab: HashMap<char, i64>,
}

#[derive(Deserialize)]
struct KokoroConfig {
    vocab: HashMap<String, i64>,
}

impl Tokenizer {
    pub(in crate::providers::tts) fn load(path: &Path) -> Result<Self, TtsError> {
        let config: KokoroConfig =
            serde_json::from_slice(&fs::read(path).map_err(|_| TtsError::Failed)?)
                .map_err(|_| TtsError::Failed)?;
        let vocab = config
            .vocab
            .into_iter()
            .filter_map(|(token, id)| {
                let mut chars = token.chars();
                let character = chars.next()?;
                chars.next().is_none().then_some((character, id))
            })
            .collect();
        Ok(Self { vocab })
    }

    pub(in crate::providers::tts) fn encode(&self, phonemes: &str) -> Result<Vec<i64>, TtsError> {
        let ids: Vec<_> = phonemes
            .chars()
            .filter_map(|character| self.vocab.get(&character).copied())
            .collect();
        (!ids.is_empty()).then_some(ids).ok_or(TtsError::Failed)
    }
}

pub(in crate::providers::tts) fn build_session(
    model: &Path,
    runtime_library: &Path,
    num_threads: i32,
) -> Result<Session, TtsError> {
    // The application initializes exactly one deployment-selected ONNX Runtime.
    initialize_ort(runtime_library).map_err(|error| {
        TtsError::IncompatibleContract(format!(
            "Kokoro ONNX Runtime initialization failed: {error}"
        ))
    })?;
    crate::providers::vad::silero::onnx_session_builder()
        .map_err(|error| TtsError::IncompatibleContract(error.to_string()))?
        .with_intra_threads(num_threads.try_into().map_err(|_| TtsError::Failed)?)
        .map_err(|error| TtsError::IncompatibleContract(error.to_string()))?
        .commit_from_file(model)
        .map_err(|error| TtsError::IncompatibleContract(error.to_string()))
}

/// Quiet kept before and after the speech of one inference.
const LEAD_SAMPLES: usize = KOKORO_SAMPLE_RATE_HZ as usize * 50 / 1_000;
const TRAIL_SAMPLES: usize = KOKORO_SAMPLE_RATE_HZ as usize * 200 / 1_000;
/// Below this the graph's output is its padding, not speech.
const SPEECH_AMPLITUDE: f32 = 0.01;

/// Bounds the quiet around one inference.
///
/// The graphs pad every waveform with quiet at each end regardless of length (0.2–0.4 s for
/// Kokoro Lite, up to 0.9 s for Bambu). Voice chat synthesizes sentence by sentence, so untrimmed
/// a two-syllable reply is almost half padding and sounds slower than a long sentence. A waveform with no speech is a pause and is
/// left as it is.
pub(in crate::providers::tts) fn trim_padding(samples: &[f32]) -> &[f32] {
    let speech = |sample: &f32| sample.abs() > SPEECH_AMPLITUDE;
    let (Some(first), Some(last)) = (
        samples.iter().position(speech),
        samples.iter().rposition(speech),
    ) else {
        return samples;
    };
    let start = first.saturating_sub(LEAD_SAMPLES);
    let end = (last + 1 + TRAIL_SAMPLES).min(samples.len());
    &samples[start..end]
}

/// The exported graph returns one complete waveform. Emit bounded PCM only after inference so
/// `SpeechOutput` can preserve its audio high-water mark without claiming model-level streaming.
pub(in crate::providers::tts) fn emit_pcm_chunks(
    samples: &[f32],
    cancelled: &AtomicBool,
    on_pcm: &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
) -> Result<(), TtsError> {
    if samples.is_empty() || samples.iter().any(|sample| !sample.is_finite()) {
        return Err(TtsError::Failed);
    }
    for chunk in samples.chunks(PCM_CHUNK_SAMPLES) {
        if cancelled.load(Ordering::Acquire) {
            return Err(TtsError::Failed);
        }
        on_pcm(PcmF32Mono::new(chunk.to_vec(), KOKORO_SAMPLE_RATE_HZ))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{LEAD_SAMPLES, TRAIL_SAMPLES, Tokenizer, trim_padding};

    #[test]
    fn unknown_phonemes_are_dropped_but_known_unicode_is_preserved() {
        let tokenizer = Tokenizer {
            vocab: [('a', 1), ('ɯ', 2)].into(),
        };
        assert_eq!(tokenizer.encode("a?ɯ").unwrap(), vec![1, 2]);
    }

    #[test]
    fn padding_around_speech_is_bounded_whatever_the_graph_emitted() {
        let speech = [0.5f32; 1_000];
        let padded = [&[0.0; 9_000][..], &speech, &[0.001; 8_000]].concat();

        let trimmed = trim_padding(&padded);

        assert_eq!(trimmed.len(), LEAD_SAMPLES + speech.len() + TRAIL_SAMPLES);
        assert_eq!(trimmed[LEAD_SAMPLES..LEAD_SAMPLES + speech.len()], speech);
    }

    #[test]
    fn short_padding_and_pure_pauses_are_left_alone() {
        let tight = [&[0.0; 10][..], &[0.5; 100], &[0.0; 10]].concat();
        assert_eq!(trim_padding(&tight), tight);

        let pause = [0.0f32; 4_800];
        assert_eq!(trim_padding(&pause), pause);
    }
}
