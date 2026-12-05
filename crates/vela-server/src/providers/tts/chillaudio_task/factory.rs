use std::sync::Arc;

use crate::{
    config::{RuntimeConfig, TtsInstanceConfig},
    providers::{ProviderLoadError, TtsProvider, factory::TtsFactory},
};

pub(super) struct ChillAudioTaskTtsFactory;

impl TtsFactory for ChillAudioTaskTtsFactory {
    fn adapter(&self) -> &'static str {
        "chillaudio_task_tts"
    }
    fn model_identity<'a>(
        &self,
        _: &'a TtsInstanceConfig,
    ) -> Result<Option<&'a str>, ProviderLoadError> {
        Ok(None)
    }
    fn build(
        &self,
        config: &TtsInstanceConfig,
        _: &RuntimeConfig,
    ) -> Result<Arc<dyn TtsProvider>, ProviderLoadError> {
        let TtsInstanceConfig::ChillAudioTaskTts(options) = config else {
            return Err(ProviderLoadError::Configuration(
                "chillaudio_task_tts factory received another adapter config".into(),
            ));
        };
        if !options.valid_selection() {
            return Err(ProviderLoadError::Configuration(
                "invalid ChillAudio Task TTS voice or language".into(),
            ));
        }
        Ok(Arc::new(super::provider::ChillAudioTaskTtsProvider::new(
            options.clone(),
        )))
    }
}

pub(super) static FACTORY: ChillAudioTaskTtsFactory = ChillAudioTaskTtsFactory;
