use std::sync::Arc;

use crate::{
    config::{AsrInstanceConfig, RuntimeConfig},
    providers::{
        AsrProvider, ProviderLoadError,
        asr::{SenseVoiceAsrProvider, sensevoice},
        factory::AsrFactory,
        factory_support::{local_model_identity, resolve, validate_threads},
    },
};

pub(super) struct SenseVoiceSherpaOfflineFactory;

impl AsrFactory for SenseVoiceSherpaOfflineFactory {
    fn adapter(&self) -> &'static str {
        "sensevoice_sherpa_offline"
    }

    fn model_identity<'a>(
        &self,
        config: &'a AsrInstanceConfig,
    ) -> Result<&'a str, ProviderLoadError> {
        match config {
            AsrInstanceConfig::SenseVoiceSherpaOffline(_) => {
                Ok(local_model_identity(self.adapter()).expect("compiled local adapter"))
            }
            _ => Err(ProviderLoadError::Configuration(
                "sensevoice_sherpa_offline factory received another adapter config".into(),
            )),
        }
    }

    fn build(
        &self,
        config: &AsrInstanceConfig,
        runtime: &RuntimeConfig,
        max_buffered_samples: usize,
    ) -> Result<Arc<dyn AsrProvider>, ProviderLoadError> {
        let AsrInstanceConfig::SenseVoiceSherpaOffline(options) = config else {
            return Err(ProviderLoadError::Configuration(
                "sensevoice_sherpa_offline factory received another adapter config".into(),
            ));
        };
        validate_threads(self.adapter(), runtime)?;
        let mut options = options.clone();
        options.num_threads = runtime.onnx.threads_for(self.adapter());
        let recognizer = crate::providers::asr::factory::build_sensevoice_recognizer(
            &options,
            &resolve(sensevoice::assets::resolve_assets())?,
        )?;
        drop(recognizer.create_stream());
        Ok(Arc::new(SenseVoiceAsrProvider {
            recognizer: Arc::new(recognizer),
            max_buffered_samples,
        }))
    }
}

pub(super) static FACTORY: SenseVoiceSherpaOfflineFactory = SenseVoiceSherpaOfflineFactory;
