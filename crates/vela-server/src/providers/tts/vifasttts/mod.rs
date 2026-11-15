//! Pure-Rust ONNX adapter for ViFastTts Ngọc Huyền Small (`dvchd/vifasttts-ngochuyen-small`).

pub mod assets;
pub mod config;
pub mod descriptor;
pub mod dsp;
pub(crate) mod factory;
pub mod frontend;
mod local;
pub mod runtime;
mod voice_catalog;

use std::path::PathBuf;

use crate::{
    config::{RuntimeConfig, VifastttsOnnxConfig},
    providers::tts::{TtsDiagnosticRequest, TtsError, TtsProvider, TtsWorker},
};

use assets::{VOICES, VifastttsAssets};
use runtime::VifastttsWorker;

pub struct ConfiguredVifasttts {
    assets: VifastttsAssets,
    options: VifastttsOnnxConfig,
    runtime_library: PathBuf,
    num_threads: i32,
    speed: f32,
}

impl ConfiguredVifasttts {
    pub fn load(
        options: &VifastttsOnnxConfig,
        runtime: &RuntimeConfig,
        assets: VifastttsAssets,
    ) -> Result<Self, TtsError> {
        if !options.valid_selection() {
            return Err(TtsError::Failed);
        }
        if !assets.acoustic.is_file() || !assets.vocoder.is_file() {
            return Err(TtsError::IncompatibleContract(
                "ViFastTts ONNX model artifacts are missing".into(),
            ));
        }
        Ok(Self {
            assets,
            options: options.clone(),
            runtime_library: runtime.onnx.library.clone(),
            num_threads: options.num_threads,
            speed: f32::from(options.speed_percent) / 100.0,
        })
    }
}

impl TtsProvider for ConfiguredVifasttts {
    fn adapter(&self) -> &'static str {
        "vifasttts_onnx"
    }

    fn open_worker(&self) -> Result<Box<dyn TtsWorker>, TtsError> {
        Ok(Box::new(VifastttsWorker::open(
            &self.assets.acoustic,
            &self.assets.vocoder,
            &self.runtime_library,
            self.num_threads,
            self.speed,
        )?))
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
        if !VOICES.iter().any(|preset| preset.id == voice) {
            return Err(TtsError::UnsupportedVoice(voice.into()));
        }
        Ok(())
    }
}
