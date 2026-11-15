use std::sync::Arc;

use crate::{
    config::{RuntimeConfig, TtsInstanceConfig},
    providers::{ProviderLoadError, TtsProvider, factory::TtsFactory, tts::EdgeTtsProvider},
};

pub(super) struct EdgeTtsFactory;

impl TtsFactory for EdgeTtsFactory {
    fn adapter(&self) -> &'static str {
        "edge_tts"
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
        let TtsInstanceConfig::EdgeTts(options) = config else {
            return Err(ProviderLoadError::Configuration(
                "edge_tts factory received another adapter config".into(),
            ));
        };
        if !options.valid_selection()
            || runtime.edge_tts.ws_url.scheme() != "wss"
            || runtime.edge_tts.ws_url.host_str().is_none()
            || runtime.edge_tts.trusted_client_token.trim().is_empty()
            || runtime.edge_tts.sec_ms_gec_version.trim().is_empty()
            || !(1..=120_000).contains(&runtime.edge_tts.timeout_ms)
        {
            return Err(ProviderLoadError::Configuration(
                "invalid Edge TTS selection or server runtime".into(),
            ));
        }
        let mut options = options.clone();
        options.ws_url = runtime.edge_tts.ws_url.clone();
        options.trusted_client_token = runtime.edge_tts.trusted_client_token.clone();
        options.sec_ms_gec_version = runtime.edge_tts.sec_ms_gec_version.clone();
        options.timeout_ms = runtime.edge_tts.timeout_ms;
        Ok(Arc::new(EdgeTtsProvider::new(options)))
    }
}

pub(super) static FACTORY: EdgeTtsFactory = EdgeTtsFactory;
