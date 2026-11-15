use std::sync::Arc;

use crate::{
    config::{RuntimeConfig, TtsInstanceConfig},
    providers::{ProviderLoadError, TtsProvider, factory::TtsFactory, tts::ChillAudioWsProvider},
};

pub(super) struct ChillAudioWsFactory;

impl TtsFactory for ChillAudioWsFactory {
    fn adapter(&self) -> &'static str {
        "chillaudio_ws"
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
        runtime: &RuntimeConfig,
    ) -> Result<Arc<dyn TtsProvider>, ProviderLoadError> {
        let TtsInstanceConfig::ChillAudioWs(options) = config else {
            return Err(ProviderLoadError::Configuration(
                "chillaudio_ws factory received another adapter config".into(),
            ));
        };
        if !crate::providers::tts::chillaudio::descriptor::DESCRIPTOR
            .capabilities
            .voices
            .is_some_and(|voices| voices.iter().any(|voice| voice.id == options.voice))
            || options.language != "vi"
            || runtime.chillaudio.ws_url.scheme() != "wss"
            || runtime.chillaudio.ws_url.host_str().is_none()
            || !(1..=120_000).contains(&runtime.chillaudio.timeout_ms)
        {
            return Err(ProviderLoadError::Configuration(
                "invalid ChillAudio selection or server runtime".into(),
            ));
        }
        let mut options = options.clone();
        options.ws_url = runtime.chillaudio.ws_url.clone();
        options.timeout_ms = runtime.chillaudio.timeout_ms;
        Ok(Arc::new(ChillAudioWsProvider::new(options)))
    }
}

pub(super) static FACTORY: ChillAudioWsFactory = ChillAudioWsFactory;
