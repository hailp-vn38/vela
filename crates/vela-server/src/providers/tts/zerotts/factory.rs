use std::sync::Arc;

use crate::{
    config::{RuntimeConfig, TtsInstanceConfig},
    providers::{
        ProviderLoadError, TtsProvider,
        factory::TtsFactory,
        factory_support::{local_model_identity, resolve, validate_threads},
        tts::zerotts::{
            assets as zerotts_assets,
            native::{ConfiguredZeroTts, ZeroTtsArtifacts},
        },
    },
};

pub(super) struct ZeroTtsOnnxFactory;

impl TtsFactory for ZeroTtsOnnxFactory {
    fn adapter(&self) -> &'static str {
        "zerotts_onnx"
    }

    fn model_identity<'a>(
        &self,
        config: &'a TtsInstanceConfig,
    ) -> Result<Option<&'a str>, ProviderLoadError> {
        match config {
            TtsInstanceConfig::ZeroTtsOnnx(_) => Ok(local_model_identity(self.adapter())),
            _ => Err(ProviderLoadError::Configuration(
                "zerotts_onnx factory received another adapter config".into(),
            )),
        }
    }

    fn build(
        &self,
        config: &TtsInstanceConfig,
        runtime: &RuntimeConfig,
    ) -> Result<Arc<dyn TtsProvider>, ProviderLoadError> {
        let TtsInstanceConfig::ZeroTtsOnnx(config) = config else {
            return Err(ProviderLoadError::Configuration(
                "zerotts_onnx factory received another adapter config".into(),
            ));
        };
        let mut config = config.clone();
        config.model = local_model_identity(self.adapter())
            .expect("compiled local adapter")
            .into();
        config.num_threads = runtime.onnx.threads_for(self.adapter());
        validate_threads(self.adapter(), runtime)?;
        if !crate::providers::tts::zerotts::descriptor::DESCRIPTOR
            .capabilities
            .voices
            .is_some_and(|voices| voices.iter().any(|voice| voice.id == config.voice))
            || config.language != "vi-VN"
            || config.num_threads <= 0
        {
            return Err(ProviderLoadError::Configuration(
                "ZeroTTS requires a supported voice, vi-VN, and positive threads".into(),
            ));
        }
        let assets = resolve(zerotts_assets::resolve_assets())?;
        Ok(Arc::new(
            ConfiguredZeroTts::load(
                ZeroTtsArtifacts {
                    config: &assets.config,
                    tokenizer: &assets.tokenizer,
                    voices_index: &assets.voices_index,
                    voices: assets.voices,
                    text_encoder: &assets.text_encoder,
                    prefix_step: &assets.prefix_step,
                    local_frame_decode: &assets.local_frame_decode,
                    codec_decode_full: &assets.codec_decode_full,
                    codec_decode_step: &assets.codec_decode_step,
                    codec_shared_data: &assets.codec_shared_data,
                    codec_metadata: &assets.codec_metadata,
                    silence_frame: &assets.silence_frame,
                },
                &runtime.onnx.library,
                config.num_threads,
                config.delivery_mode,
            )
            .map_err(|error| ProviderLoadError::Provider(error.to_string()))?,
        ))
    }
}

pub(super) static FACTORY: ZeroTtsOnnxFactory = ZeroTtsOnnxFactory;
