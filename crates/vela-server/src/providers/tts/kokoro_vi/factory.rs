use std::sync::Arc;

use crate::{
    config::{RuntimeConfig, TtsInstanceConfig},
    providers::{
        ProviderLoadError, TtsProvider,
        factory::TtsFactory,
        factory_support::{local_model_identity, resolve, validate_threads},
        tts::kokoro_vi::{ConfiguredKokoroVi, KokoroViArtifacts, assets as kokoro_assets},
    },
};

pub(super) struct KokoroViOnnxFactory;

impl TtsFactory for KokoroViOnnxFactory {
    fn adapter(&self) -> &'static str {
        "kokoro_vi_onnx"
    }
    fn model_identity<'a>(
        &self,
        config: &'a TtsInstanceConfig,
    ) -> Result<Option<&'a str>, ProviderLoadError> {
        match config {
            TtsInstanceConfig::KokoroViOnnx(_) => Ok(local_model_identity(self.adapter())),
            _ => Err(ProviderLoadError::Configuration(
                "kokoro_vi_onnx factory received another adapter config".into(),
            )),
        }
    }
    fn build(
        &self,
        config: &TtsInstanceConfig,
        runtime: &RuntimeConfig,
    ) -> Result<Arc<dyn TtsProvider>, ProviderLoadError> {
        let TtsInstanceConfig::KokoroViOnnx(options) = config else {
            return Err(ProviderLoadError::Configuration(
                "kokoro_vi_onnx factory received another adapter config".into(),
            ));
        };
        let mut options = options.clone();
        options.model = local_model_identity(self.adapter())
            .expect("compiled local adapter")
            .into();
        options.num_threads = runtime.onnx.threads_for(self.adapter());
        validate_threads(self.adapter(), runtime)?;
        if !options.valid_selection() {
            return Err(ProviderLoadError::Configuration("Kokoro Vietnamese requires vi-VN, a supported voice, positive threads, and speed_percent 50..=200".into()));
        }
        let assets = resolve(kokoro_assets::resolve_assets())?;
        if assets.voicepack(&options.voice).is_none() {
            return Err(ProviderLoadError::MissingArtifact(format!(
                "voicepack_{}",
                options.voice
            )));
        }
        Ok(Arc::new(
            ConfiguredKokoroVi::load(
                &options,
                runtime,
                KokoroViArtifacts {
                    model: &assets.model,
                    config: &assets.config,
                    voicepacks: &assets.voicepacks,
                    g2p_dictionary: &assets.g2p_dictionary,
                },
            )
            .map_err(|error| ProviderLoadError::Provider(error.to_string()))?,
        ))
    }
}

pub(super) static FACTORY: KokoroViOnnxFactory = KokoroViOnnxFactory;
