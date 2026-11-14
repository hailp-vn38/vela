use std::sync::atomic::{AtomicBool, Ordering};

use ort::{session::Session, value::Tensor};

use crate::{
    audio::PcmF32Mono,
    providers::tts::{
        TtsError, TtsSynthesisRequest, TtsWorker,
        kokoro_common::{KOKORO_SAMPLE_RATE_HZ, build_session, emit_pcm_chunks},
    },
};

use super::{ConfiguredKokoroViLite, assets::voice_index, frontend::Frontend};

/// Quiet kept before and after the speech of one inference.
const LEAD_SAMPLES: usize = KOKORO_SAMPLE_RATE_HZ as usize * 50 / 1_000;
const TRAIL_SAMPLES: usize = KOKORO_SAMPLE_RATE_HZ as usize * 200 / 1_000;
/// Below this the graph's output is its padding, not speech.
const SPEECH_AMPLITUDE: f32 = 0.01;

/// Bounds the quiet around one inference.
///
/// The graph pads every waveform with 0.2–0.4 s of quiet at each end regardless of length. Voice
/// chat synthesizes sentence by sentence, so untrimmed a two-syllable reply is almost half
/// padding and sounds slower than a long sentence. A waveform with no speech is a pause and is
/// left as it is.
fn trim_padding(samples: &[f32]) -> &[f32] {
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

pub(super) struct KokoroViLiteWorker {
    session: Session,
    frontend: Frontend,
    default_voice: String,
    speed: f32,
}

impl KokoroViLiteWorker {
    pub(super) fn open(config: &ConfiguredKokoroViLite) -> Result<Self, TtsError> {
        if !config.speed.is_finite() || config.speed <= 0.0 {
            return Err(TtsError::Failed);
        }
        Ok(Self {
            session: build_session(
                &config.assets.model,
                &config.runtime_library,
                config.num_threads,
            )?,
            frontend: Frontend::open(&config.assets.g2p_dictionary, config.tokenizer.clone())?,
            default_voice: config.options.voice.clone(),
            speed: config.speed,
        })
    }
}

impl TtsWorker for KokoroViLiteWorker {
    fn warmup(&mut self) -> Result<(), TtsError> {
        crate::providers::tts::warmup_retained_worker(self, "Xin chào.", KOKORO_SAMPLE_RATE_HZ)
    }

    fn synthesize(
        &mut self,
        request: &TtsSynthesisRequest,
        cancelled: &AtomicBool,
        on_pcm: &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
    ) -> Result<(), TtsError> {
        let voice_id =
            if request.selection.voice.is_empty() || request.selection.voice == "__readiness__" {
                self.default_voice.as_str()
            } else {
                request.selection.voice.as_str()
            };
        let voice =
            voice_index(voice_id).ok_or_else(|| TtsError::UnsupportedVoice(voice_id.to_owned()))?;
        // One inference per chunk: the graph accepts at most 512 tokens.
        for ids in self.frontend.token_chunks(&request.text)? {
            if cancelled.load(Ordering::Acquire) {
                return Err(TtsError::Failed);
            }
            let outputs = self.session.run(ort::inputs! {
                "input_ids" => Tensor::<i64>::from_array(([1usize, ids.len()], ids)).map_err(|_| TtsError::Failed)?,
                "speed" => Tensor::<f32>::from_array(([1usize], vec![self.speed])).map_err(|_| TtsError::Failed)?,
                "voice" => Tensor::<i64>::from_array(([1usize], vec![voice])).map_err(|_| TtsError::Failed)?,
            }).map_err(|_| TtsError::Failed)?;
            let samples = outputs["waveform"]
                .try_extract_tensor::<f32>()
                .map_err(|_| TtsError::Failed)?
                .1;
            emit_pcm_chunks(trim_padding(samples), cancelled, on_pcm)?;
        }
        Ok(())
    }

    fn reset(&mut self) -> Result<(), TtsError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{LEAD_SAMPLES, TRAIL_SAMPLES, trim_padding};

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
