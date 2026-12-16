use std::sync::atomic::{AtomicBool, Ordering};

use ort::{session::Session, value::Tensor};

use crate::{
    audio::PcmF32Mono,
    providers::tts::{
        TtsError, TtsSynthesisRequest, TtsWorker,
        kokoro_common::{KOKORO_SAMPLE_RATE_HZ, build_session, emit_pcm_chunks, trim_padding},
    },
};

use super::{ConfiguredKokoroViLite, assets::voice_index, frontend::Frontend};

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
        let voice_id = request
            .selection
            .voice()
            .filter(|voice| !voice.is_empty())
            .unwrap_or(&self.default_voice);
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
