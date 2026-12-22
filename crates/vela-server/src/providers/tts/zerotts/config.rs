use crate::config::defaults::{
    default_asr_threads, default_tts_model, default_tts_voice, default_vietnamese_language,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ZeroTtsDeliveryMode {
    File,
    #[default]
    Stream,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ZeroTtsOnnxConfig {
    #[serde(default = "default_tts_model")]
    #[serde(skip_serializing)]
    pub model: String,
    #[serde(default = "default_asr_threads")]
    #[serde(skip_serializing)]
    pub num_threads: i32,
    #[serde(default = "default_tts_voice")]
    pub voice: String,
    #[serde(default = "default_vietnamese_language")]
    pub language: String,
    #[serde(default)]
    pub delivery_mode: ZeroTtsDeliveryMode,
    #[serde(default)]
    pub preload: bool,
}
impl Default for ZeroTtsOnnxConfig {
    fn default() -> Self {
        Self {
            model: default_tts_model(),
            num_threads: default_asr_threads(),
            voice: default_tts_voice(),
            language: default_vietnamese_language(),
            delivery_mode: ZeroTtsDeliveryMode::Stream,
            preload: false,
        }
    }
}

pub(crate) fn validate_config(
    value: &Value,
) -> Result<String, crate::providers::provider_config::ProviderConfigError> {
    crate::providers::provider_config::canonical::<DesiredZeroTtsConfig, _>(value, |config| {
        super::descriptor::DESCRIPTOR
            .capabilities
            .voices
            .is_some_and(|voices| voices.iter().any(|voice| voice.id == config.voice))
            && config.language == "vi-VN"
    })
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DesiredZeroTtsConfig {
    voice: String,
    #[serde(default = "default_vietnamese_language")]
    language: String,
    #[serde(default)]
    preload: bool,
    #[serde(default)]
    delivery_mode: crate::config::ZeroTtsDeliveryMode,
}
