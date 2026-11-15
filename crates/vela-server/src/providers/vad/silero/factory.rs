use std::sync::Arc;

use crate::{
    config::{RuntimeConfig, VadInstanceConfig},
    providers::{
        ProviderLoadError, VadProvider,
        factory::VadFactory,
        factory_support::{local_model_identity, path, resolve, validate_threads},
        vad::{LoadedSileroVad, silero::assets as silero_assets},
    },
};

pub(super) struct SileroOnnxFactory;

impl VadFactory for SileroOnnxFactory {
    fn adapter(&self) -> &'static str {
        "silero_onnx"
    }

    fn logical_timing(&self, config_json: &str) -> Option<(crate::audio::VadSegmenterConfig, u64)> {
        let configuration =
            serde_json::from_str::<crate::config::SileroOnnxConfig>(config_json).ok()?;
        Some(crate::providers::vad_timing(
            &VadInstanceConfig::SileroOnnx(configuration),
        ))
    }

    fn model_identity<'a>(
        &self,
        config: &'a VadInstanceConfig,
    ) -> Result<&'a str, ProviderLoadError> {
        match config {
            VadInstanceConfig::SileroOnnx(_) => {
                Ok(local_model_identity(self.adapter()).expect("compiled local adapter"))
            }
            #[cfg(feature = "qualification-providers")]
            VadInstanceConfig::QualificationVad(_) => Err(ProviderLoadError::Configuration(
                "silero factory received qualification config".into(),
            )),
        }
    }

    fn build(
        &self,
        config: &VadInstanceConfig,
        runtime: &RuntimeConfig,
    ) -> Result<Arc<dyn VadProvider>, ProviderLoadError> {
        validate_threads(self.adapter(), runtime)?;
        #[allow(irrefutable_let_patterns)] // Qualification builds add another VAD variant.
        let VadInstanceConfig::SileroOnnx(_) = config else {
            return Err(ProviderLoadError::Configuration(
                "silero factory received qualification config".into(),
            ));
        };
        let assets = resolve(silero_assets::resolve_assets())?;
        Ok(Arc::new(
            LoadedSileroVad::load(
                path(&assets.model),
                runtime.onnx.library.clone(),
                runtime.onnx.threads_for(self.adapter()),
            )
            .map_err(|error| ProviderLoadError::Provider(error.to_string()))?,
        ))
    }
}

pub(super) static FACTORY: SileroOnnxFactory = SileroOnnxFactory;
