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
    use super::Tokenizer;

    #[test]
    fn unknown_phonemes_are_dropped_but_known_unicode_is_preserved() {
        let tokenizer = Tokenizer {
            vocab: [('a', 1), ('ɯ', 2)].into(),
        };
        assert_eq!(tokenizer.encode("a?ɯ").unwrap(), vec![1, 2]);
    }
}
