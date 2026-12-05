use std::sync::Arc;

use crate::{
    config::{AsrInstanceConfig, RuntimeConfig},
    providers::{AsrProvider, ProviderLoadError, factory::AsrFactory},
};

pub(super) struct ChillAudioTaskAsrFactory;

impl AsrFactory for ChillAudioTaskAsrFactory {
    fn adapter(&self) -> &'static str {
        "chillaudio_task_asr"
    }

    fn model_identity<'a>(
        &self,
        config: &'a AsrInstanceConfig,
    ) -> Result<&'a str, ProviderLoadError> {
        match config {
            AsrInstanceConfig::ChillAudioTaskAsr(_) => Ok(super::config::MODEL_ID),
            _ => Err(ProviderLoadError::Configuration(
                "chillaudio_task_asr factory received another adapter config".into(),
            )),
        }
    }

    fn build(
        &self,
        config: &AsrInstanceConfig,
        _: &RuntimeConfig,
        max_buffered_samples: usize,
    ) -> Result<Arc<dyn AsrProvider>, ProviderLoadError> {
        let AsrInstanceConfig::ChillAudioTaskAsr(options) = config else {
            return Err(ProviderLoadError::Configuration(
                "chillaudio_task_asr factory received another adapter config".into(),
            ));
        };
        if !options.valid_selection() {
            return Err(ProviderLoadError::Configuration(
                "invalid ChillAudio Task ASR language".into(),
            ));
        }
        Ok(Arc::new(super::provider::ChillAudioTaskAsrProvider {
            language: options.language.clone(),
            max_buffered_samples,
        }))
    }
}

pub(super) static FACTORY: ChillAudioTaskAsrFactory = ChillAudioTaskAsrFactory;
