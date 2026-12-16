use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use ort::{session::Session, value::Tensor};

use crate::{
    audio::PcmF32Mono,
    providers::tts::{
        TtsError, TtsSynthesisRequest, TtsWorker,
        kokoro_common::{KOKORO_SAMPLE_RATE_HZ, build_session, emit_pcm_chunks, trim_padding},
    },
};

use super::{ConfiguredBambu, Voices, frontend::Frontend};

/// Width of one PL-BERT state per token.
const BERT_DIM: usize = 768;

/// Holds the two graphs of one inference: PL-BERT reads the token ids, then the synthesizer
/// turns ids, PL-BERT states, the voice's style vector and the speed into a 24 kHz waveform.
pub(super) struct BambuWorker {
    bert: Session,
    synth: Session,
    frontend: Frontend,
    voices: Arc<Voices>,
    default_voice: String,
    speed: f32,
}

impl BambuWorker {
    pub(super) fn open(config: &ConfiguredBambu) -> Result<Self, TtsError> {
        if !config.speed.is_finite() || config.speed <= 0.0 {
            return Err(TtsError::Failed);
        }
        let assets = &config.assets;
        let session = |model| build_session(model, &config.runtime_library, config.num_threads);
        Ok(Self {
            bert: session(&assets.bert)?,
            synth: session(&assets.synth)?,
            frontend: Frontend::open(
                &assets.g2p_dictionary,
                &assets.symbols,
                &assets.kokoro_config,
            )?,
            voices: Arc::clone(&config.voices),
            default_voice: config.options.voice.clone(),
            speed: config.speed,
        })
    }

    fn infer(&mut self, ids: Vec<i64>, style: &[f32]) -> Result<Vec<f32>, TtsError> {
        let tokens = ids.len();
        let bert = self
            .bert
            .run(ort::inputs! {
                "input_ids" => Tensor::<i64>::from_array(([1usize, tokens], ids.clone())).map_err(|_| TtsError::Failed)?,
            })
            .map_err(|_| TtsError::Failed)?;
        let states = bert["bd"]
            .try_extract_tensor::<f32>()
            .map_err(|_| TtsError::Failed)?
            .1
            .to_vec();
        if states.len() != tokens * BERT_DIM {
            return Err(TtsError::IncompatibleContract(
                "Bambu PL-BERT returned an unexpected shape".into(),
            ));
        }
        let synth = self
            .synth
            .run(ort::inputs! {
                "input_ids" => Tensor::<i64>::from_array(([1usize, tokens], ids)).map_err(|_| TtsError::Failed)?,
                "bd" => Tensor::<f32>::from_array(([1usize, tokens, BERT_DIM], states)).map_err(|_| TtsError::Failed)?,
                "style" => Tensor::<f32>::from_array(([1usize, style.len()], style.to_vec())).map_err(|_| TtsError::Failed)?,
                "speed" => Tensor::<f32>::from_array(([1usize], vec![self.speed])).map_err(|_| TtsError::Failed)?,
            })
            .map_err(|_| TtsError::Failed)?;
        Ok(synth["wav"]
            .try_extract_tensor::<f32>()
            .map_err(|_| TtsError::Failed)?
            .1
            .to_vec())
    }
}

impl TtsWorker for BambuWorker {
    fn warmup(&mut self) -> Result<(), TtsError> {
        crate::providers::tts::warmup_retained_worker(
            self,
            "Xin chào, rất vui được gặp bạn.",
            KOKORO_SAMPLE_RATE_HZ,
        )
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
            .unwrap_or(&self.default_voice)
            .to_owned();
        let voices = Arc::clone(&self.voices);
        let style = voices
            .get(&voice_id)
            .ok_or(TtsError::UnsupportedVoice(voice_id))?;
        for ids in self.frontend.token_chunks(&request.text)? {
            if cancelled.load(Ordering::Acquire) {
                return Err(TtsError::Failed);
            }
            let samples = self.infer(ids, style)?;
            emit_pcm_chunks(trim_padding(&samples), cancelled, on_pcm)?;
        }
        Ok(())
    }

    fn reset(&mut self) -> Result<(), TtsError> {
        Ok(())
    }
}
