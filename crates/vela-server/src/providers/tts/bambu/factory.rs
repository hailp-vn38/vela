use std::sync::Arc;

use crate::{
    config::{RuntimeConfig, TtsInstanceConfig},
    providers::{
        ProviderLoadError, TtsProvider,
        factory::TtsFactory,
        factory_support::{local_model_identity, resolve, validate_threads},
        tts::bambu::{ConfiguredBambu, assets as bambu_assets},
    },
};

pub(super) struct BambuOnnxFactory;

impl TtsFactory for BambuOnnxFactory {
    fn adapter(&self) -> &'static str {
        "bambu_onnx"
    }
    fn model_identity<'a>(
        &self,
        config: &'a TtsInstanceConfig,
    ) -> Result<Option<&'a str>, ProviderLoadError> {
        match config {
            TtsInstanceConfig::BambuOnnx(_) => Ok(local_model_identity(self.adapter())),
            _ => Err(ProviderLoadError::Configuration(
                "bambu_onnx factory received another adapter config".into(),
            )),
        }
    }
    fn build(
        &self,
        config: &TtsInstanceConfig,
        runtime: &RuntimeConfig,
    ) -> Result<Arc<dyn TtsProvider>, ProviderLoadError> {
        let TtsInstanceConfig::BambuOnnx(options) = config else {
            return Err(ProviderLoadError::Configuration(
                "bambu_onnx factory received another adapter config".into(),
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
                "Bambu Breeze requires vi-VN, a supported voice, positive threads, and speed_percent 50..=200".into(),
            ));
        }
        let assets = resolve(bambu_assets::resolve_assets())?;
        Ok(Arc::new(
            ConfiguredBambu::load(&options, runtime, assets)
                .map_err(|error| ProviderLoadError::Provider(error.to_string()))?,
        ))
    }
}

pub(super) static FACTORY: BambuOnnxFactory = BambuOnnxFactory;
