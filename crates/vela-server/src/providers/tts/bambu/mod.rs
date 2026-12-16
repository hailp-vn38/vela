//! Native ONNX adapter for Bambu Breeze (`Achilles822/bambu-breeze`), a Vietnamese StyleTTS 2
//! model fine-tuned from Kokoro-82M.
//!
//! Two graphs run per sentence: PL-BERT, then the synthesizer. Each voice is a fixed 256-value
//! style vector. Phonemes come from the model's reference frontend, ported in-process on top of
//! the SEA-G2P dictionary: there is no Python sidecar.

pub mod assets;
pub mod config;
pub(crate) mod descriptor;
pub(crate) mod factory;
mod frontend;
mod local;
mod runtime;
mod voice_catalog;

use std::{collections::HashMap, path::PathBuf, sync::Arc};

use crate::{
    config::{BambuOnnxConfig, RuntimeConfig},
    providers::tts::{TtsDiagnosticRequest, TtsError, TtsProvider, TtsWorker},
};

use assets::{BambuAssets, VOICES, is_voice};
use runtime::BambuWorker;

/// Voice id → style vector.
type Voices = HashMap<String, Vec<f32>>;

const STYLE_DIM: usize = 256;

/// Immutable factory state. ONNX sessions and the G2P dictionary are worker-owned.
pub struct ConfiguredBambu {
    assets: BambuAssets,
    options: BambuOnnxConfig,
    voices: Arc<Voices>,
    runtime_library: PathBuf,
    num_threads: i32,
    speed: f32,
}

fn load_voices(assets: &BambuAssets) -> Result<Voices, TtsError> {
    VOICES
        .iter()
        .map(|voice| {
            let style: ndarray::ArrayD<f32> = ndarray_npy::read_npy(assets.voice(voice.id))
                .map_err(|error| {
                    TtsError::IncompatibleContract(format!(
                        "Bambu voice {} is unreadable: {error}",
                        voice.id
                    ))
                })?;
            if style.len() != STYLE_DIM || style.iter().any(|value| !value.is_finite()) {
                return Err(TtsError::IncompatibleContract(format!(
                    "Bambu voice {} is not a {STYLE_DIM}-value style vector",
                    voice.id
                )));
            }
            Ok((voice.id.to_owned(), style.iter().copied().collect()))
        })
        .collect()
}

impl ConfiguredBambu {
    pub fn load(
        options: &BambuOnnxConfig,
        runtime: &RuntimeConfig,
        assets: BambuAssets,
    ) -> Result<Self, TtsError> {
        if !options.valid_selection() {
            return Err(TtsError::Failed);
        }
        if !assets.bert.is_file() || !assets.synth.is_file() || !assets.g2p_dictionary.is_file() {
            return Err(TtsError::IncompatibleContract(
                "Bambu model graphs or G2P dictionary artifact is missing".into(),
            ));
        }
        // Graph validation and warmup belong to the exact retained workers.
        Ok(Self {
            voices: Arc::new(load_voices(&assets)?),
            assets,
            options: options.clone(),
            runtime_library: runtime.onnx.library.clone(),
            num_threads: options.num_threads,
            speed: f32::from(options.speed_percent) / 100.0,
        })
    }
}

impl TtsProvider for ConfiguredBambu {
    fn adapter(&self) -> &'static str {
        "bambu_onnx"
    }

    fn open_worker(&self) -> Result<Box<dyn TtsWorker>, TtsError> {
        Ok(Box::new(BambuWorker::open(self)?))
    }

    fn validate_diagnostic(&self, request: &TtsDiagnosticRequest) -> Result<(), TtsError> {
        let voice = request.voice.as_deref().unwrap_or(&self.options.voice);
        let language = request
            .language
            .as_deref()
            .unwrap_or(&self.options.language);
        if language != "vi-VN" {
            return Err(TtsError::UnsupportedLanguage(language.into()));
        }
        if !is_voice(voice) {
            return Err(TtsError::UnsupportedVoice(voice.into()));
        }
        Ok(())
    }
}
