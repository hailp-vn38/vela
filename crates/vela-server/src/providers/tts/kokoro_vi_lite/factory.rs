use std::sync::Arc;

use crate::{
    config::{RuntimeConfig, TtsInstanceConfig},
    providers::{
        ProviderLoadError, TtsProvider,
        factory::TtsFactory,
        factory_support::{local_model_identity, resolve, validate_threads},
        tts::kokoro_vi_lite::{ConfiguredKokoroViLite, assets as kokoro_lite_assets},
    },
};

pub(super) struct KokoroViLiteOnnxFactory;

impl TtsFactory for KokoroViLiteOnnxFactory {
    fn adapter(&self) -> &'static str {
        "kokoro_vi_lite_onnx"
    }
    fn model_identity<'a>(
        &self,
        config: &'a TtsInstanceConfig,
    ) -> Result<Option<&'a str>, ProviderLoadError> {
        match config {
            TtsInstanceConfig::KokoroViLiteOnnx(_) => Ok(local_model_identity(self.adapter())),
            _ => Err(ProviderLoadError::Configuration(
                "kokoro_vi_lite_onnx factory received another adapter config".into(),
            )),
        }
    }
    fn build(
        &self,
        config: &TtsInstanceConfig,
        runtime: &RuntimeConfig,
    ) -> Result<Arc<dyn TtsProvider>, ProviderLoadError> {
        let TtsInstanceConfig::KokoroViLiteOnnx(options) = config else {
            return Err(ProviderLoadError::Configuration(
                "kokoro_vi_lite_onnx factory received another adapter config".into(),
            ));
        };
        let mut options = options.clone();
        options.model = local_model_identity(self.adapter())
            .expect("compiled local adapter")
            .into();
        options.num_threads = runtime.onnx.threads_for(self.adapter());
        validate_threads(self.adapter(), runtime)?;
        if !options.valid_selection() {
            return Err(ProviderLoadError::Configuration(
                "Kokoro Vietnamese Lite requires vi-VN, a supported voice, positive threads, and speed_percent 50..=200".into(),
            ));
        }
        let assets = resolve(kokoro_lite_assets::resolve_assets())?;
        Ok(Arc::new(
            ConfiguredKokoroViLite::load(&options, runtime, assets)
                .map_err(|error| ProviderLoadError::Provider(error.to_string()))?,
        ))
    }
}

pub(super) static FACTORY: KokoroViLiteOnnxFactory = KokoroViLiteOnnxFactory;
