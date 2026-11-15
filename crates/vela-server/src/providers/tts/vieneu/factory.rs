use std::sync::Arc;

use crate::{
    config::{RuntimeConfig, TtsInstanceConfig},
    providers::{
        ProviderLoadError, TtsProvider,
        factory::TtsFactory,
        factory_support::{resolve, validate_threads},
        tts::vieneu::{ConfiguredVieneuNative, assets as vieneu_assets},
    },
};

pub(super) struct VieneuNativeFactory;

impl TtsFactory for VieneuNativeFactory {
    fn adapter(&self) -> &'static str {
        "vieneu"
    }

    fn model_identity<'a>(
        &self,
        config: &'a TtsInstanceConfig,
    ) -> Result<Option<&'a str>, ProviderLoadError> {
        match config {
            TtsInstanceConfig::Vieneu(options) => Ok(Some(options.model.as_str())),
            _ => Err(ProviderLoadError::Configuration(
                "vieneu factory received another adapter config".into(),
            )),
        }
    }

    fn build(
        &self,
        config: &TtsInstanceConfig,
        runtime: &RuntimeConfig,
    ) -> Result<Arc<dyn TtsProvider>, ProviderLoadError> {
        let TtsInstanceConfig::Vieneu(options) = config else {
            return Err(ProviderLoadError::Configuration(
                "vieneu factory received another adapter config".into(),
            ));
        };
        validate_threads(self.adapter(), runtime)?;
        let mut options = options.clone();
        if options.model.trim().is_empty() {
            options.model = crate::providers::tts::vieneu::config::MODEL_ID.into();
        }
        options.num_threads = runtime.onnx.threads_for(self.adapter());
        let model = options.parsed_model().ok_or_else(|| {
            ProviderLoadError::Configuration("unsupported VieNeu model selection".into())
        })?;
        Ok(Arc::new(
            ConfiguredVieneuNative::load(
                resolve(vieneu_assets::resolve_model_assets(model))?,
                options,
                &runtime.onnx.library,
            )
            .map_err(|error| ProviderLoadError::Provider(error.to_string()))?,
        ))
    }
}

pub(super) static FACTORY: VieneuNativeFactory = VieneuNativeFactory;
