//! Native VieNeu v3 Turbo and v3 Nano inference with retained ONNX workers and SEA-G2P.
pub mod assets;
pub mod config;
pub mod contract;
pub mod descriptor;
pub(crate) mod factory;
mod local;
mod runtime;
pub mod text;
mod voice_catalog;

use std::path::Path;

use crate::providers::{
    tts::{TtsDiagnosticRequest, TtsError, TtsProvider, TtsWorker},
    vad::initialize_ort,
};
use assets::VieneuModelAssets;
use config::VieneuNativeConfig;
use runtime::{NativeState, VieneuWorker};

pub(crate) struct ConfiguredVieneuNative {
    state: NativeState,
    assets: VieneuModelAssets,
    options: VieneuNativeConfig,
}

impl ConfiguredVieneuNative {
    pub(crate) fn load(
        assets: VieneuModelAssets,
        options: VieneuNativeConfig,
        library: &Path,
    ) -> Result<Self, TtsError> {
        if !options.valid_selection() {
            return Err(TtsError::Failed);
        }
        initialize_ort(library)
            .map_err(|error| TtsError::IncompatibleContract(error.to_string()))?;
        Ok(Self {
            state: NativeState::load(&assets)?,
            assets,
            options,
        })
    }
}

impl TtsProvider for ConfiguredVieneuNative {
    fn adapter(&self) -> &'static str {
        "vieneu"
    }

    fn model_id(&self) -> Option<&str> {
        Some(&self.options.model)
    }

    fn open_worker(&self) -> Result<Box<dyn TtsWorker>, TtsError> {
        Ok(Box::new(VieneuWorker::open(
            &self.state,
            &self.assets,
            &self.options,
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
        if !self.state.supports_voice(voice) {
            return Err(TtsError::UnsupportedVoice(voice.into()));
        }
        Ok(())
    }
}
