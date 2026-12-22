use crate::config::{
    SecretString,
    defaults::{
        default_chillaudio_app_key, default_chillaudio_timeout_ms, default_chillaudio_token,
        default_chillaudio_voice, default_chillaudio_ws_url,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ChillAudioWsConfig {
    #[serde(default = "default_chillaudio_ws_url")]
    #[serde(skip_serializing)]
    pub ws_url: Url,
    #[serde(default = "default_chillaudio_app_key")]
    #[serde(skip_serializing)]
    pub app_key: SecretString,
    #[serde(default = "default_chillaudio_token")]
    #[serde(skip_serializing)]
    pub token: SecretString,
    #[serde(default = "default_chillaudio_voice")]
    pub voice: String,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default = "default_chillaudio_timeout_ms")]
    #[serde(skip_serializing)]
    pub timeout_ms: u64,
    #[serde(default)]
    pub preload: bool,
}

fn default_language() -> String {
    "vi".into()
}

pub(crate) fn validate_config(
    value: &Value,
) -> Result<String, crate::providers::provider_config::ProviderConfigError> {
    crate::providers::provider_config::canonical::<DesiredChillAudioConfig, _>(value, |config| {
        super::descriptor::DESCRIPTOR
            .capabilities
            .voices
            .is_some_and(|voices| voices.iter().any(|voice| voice.id == config.voice))
            && config.language == "vi"
    })
}

pub(crate) fn apply_deployment_config(
    object: &mut serde_json::Map<String, Value>,
    runtime: &crate::config::RuntimeConfig,
) {
    object.insert("ws_url".into(), runtime.chillaudio.ws_url.as_str().into());
    object.insert("timeout_ms".into(), runtime.chillaudio.timeout_ms.into());
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DesiredChillAudioConfig {
    voice: String,
    #[serde(default = "default_language")]
    language: String,
    #[serde(default)]
    preload: bool,
}

impl std::fmt::Debug for ChillAudioWsConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChillAudioWsConfig")
            .field("ws_url", &"[REDACTED]")
            .field("app_key", &self.app_key)
            .field("token", &self.token)
            .field("voice", &self.voice)
            .field("language", &self.language)
            .field("timeout_ms", &self.timeout_ms)
            .field("preload", &self.preload)
            .finish()
    }
}
