//! Native ONNX adapter for Kokoro Vietnamese Lite (`loanhviet/Kokoro-Vietnamese-Lite`).
//!
//! Unlike the ContextBox `kokoro_vi_onnx` adapter, voices are embedded in the graph and selected
//! by index, and phonemes come from the SEA-G2P dictionary in-process: there are no voicepacks
//! and no G2P sidecar.

pub mod assets;
pub mod config;
pub(crate) mod descriptor;
mod frontend;
mod runtime;

use std::{path::PathBuf, sync::atomic::AtomicBool};

use crate::{
    audio::PcmF32Mono,
    config::{KokoroViLiteOnnxConfig, RuntimeConfig},
    providers::tts::{
        TtsBinding, TtsDiagnosticRequest, TtsError, TtsProvider, TtsSynthesisRequest, TtsWorker,
        kokoro_common::{KOKORO_SAMPLE_RATE_HZ, Tokenizer},
    },
};

use assets::{KokoroViLiteAssets, voice_index};
use runtime::KokoroViLiteWorker;

/// Immutable factory state. The ONNX session and dictionary mapping are worker-owned.
pub struct ConfiguredKokoroViLite {
    assets: KokoroViLiteAssets,
    options: KokoroViLiteOnnxConfig,
    tokenizer: Tokenizer,
    runtime_library: PathBuf,
    num_threads: i32,
    speed: f32,
}

impl ConfiguredKokoroViLite {
    pub fn load(
        options: &KokoroViLiteOnnxConfig,
        runtime: &RuntimeConfig,
        assets: KokoroViLiteAssets,
    ) -> Result<Self, TtsError> {
        if !options.valid_selection() {
            return Err(TtsError::Failed);
        }
        if !assets.model.is_file() || !assets.g2p_dictionary.is_file() {
            return Err(TtsError::IncompatibleContract(
                "Kokoro Lite model or G2P dictionary artifact is missing".into(),
            ));
        }
        // Graph validation and warmup belong to the exact retained workers.
        Ok(Self {
            tokenizer: Tokenizer::load(&assets.config)?,
            assets,
            options: options.clone(),
            runtime_library: runtime.onnx.library.clone(),
            num_threads: options.num_threads,
            speed: f32::from(options.speed_percent) / 100.0,
        })
    }
}

impl TtsProvider for ConfiguredKokoroViLite {
    fn adapter(&self) -> &'static str {
        "kokoro_vi_lite_onnx"
    }

    fn open_worker(&self) -> Result<Box<dyn TtsWorker>, TtsError> {
        Ok(Box::new(KokoroViLiteWorker::open(self)?))
    }

    fn synthesize(&self, text: &str) -> Result<PcmF32Mono, TtsError> {
        let mut samples = Vec::new();
        self.synthesize_stream(text, &mut |pcm| {
            if pcm.sample_rate_hz() != KOKORO_SAMPLE_RATE_HZ {
                return Err(TtsError::Failed);
            }
            samples.extend_from_slice(pcm.samples());
            Ok(())
        })?;
        if samples.is_empty() {
            return Err(TtsError::Failed);
        }
        Ok(PcmF32Mono::new(samples, KOKORO_SAMPLE_RATE_HZ))
    }

    fn synthesize_stream(
        &self,
        text: &str,
        on_pcm: &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
    ) -> Result<(), TtsError> {
        self.synthesize_diagnostic(
            &TtsDiagnosticRequest {
                text: text.into(),
                voice: None,
                language: None,
            },
            &AtomicBool::new(false),
            on_pcm,
        )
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
        if voice_index(voice).is_none() {
            return Err(TtsError::UnsupportedVoice(voice.into()));
        }
        Ok(())
    }

    fn synthesize_diagnostic(
        &self,
        request: &TtsDiagnosticRequest,
        cancelled: &AtomicBool,
        on_pcm: &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
    ) -> Result<(), TtsError> {
        self.validate_diagnostic(request)?;
        self.open_worker()?.synthesize(
            &TtsSynthesisRequest {
                text: request.text.clone(),
                selection: TtsBinding {
                    voice: request
                        .voice
                        .clone()
                        .unwrap_or_else(|| self.options.voice.clone()),
                    language: request
                        .language
                        .clone()
                        .unwrap_or_else(|| self.options.language.clone()),
                },
            },
            cancelled,
            on_pcm,
        )
    }
}
