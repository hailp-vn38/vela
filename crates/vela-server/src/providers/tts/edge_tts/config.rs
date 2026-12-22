use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use crate::config::defaults::{
    default_edge_tts_sec_ms_gec_version, default_edge_tts_timeout_ms,
    default_edge_tts_trusted_client_token, default_edge_tts_voice, default_edge_tts_ws_url,
};

pub const MIN_SPEED_PERCENT: u16 = 50;
pub const MAX_SPEED_PERCENT: u16 = 200;
pub const DEFAULT_SPEED_PERCENT: u16 = 100;
pub const MIN_PITCH_HZ: i16 = -50;
pub const MAX_PITCH_HZ: i16 = 50;

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(from = "RawEdgeTtsConfig")]
pub struct EdgeTtsConfig {
    #[serde(skip_serializing)]
    pub ws_url: Url,
    #[serde(skip_serializing)]
    pub trusted_client_token: String,
    #[serde(skip_serializing)]
    pub sec_ms_gec_version: String,
    #[serde(skip_serializing)]
    pub timeout_ms: u64,
    pub voice: String,
    pub language: String,
    pub speed_percent: u16,
    pub pitch_hz: i16,
    pub preload: bool,
}

impl EdgeTtsConfig {
    pub fn valid_selection(&self) -> bool {
        super::voices::is_valid_voice_and_language(&self.voice, &self.language)
            && (MIN_SPEED_PERCENT..=MAX_SPEED_PERCENT).contains(&self.speed_percent)
            && (MIN_PITCH_HZ..=MAX_PITCH_HZ).contains(&self.pitch_hz)
    }
}

impl std::fmt::Debug for EdgeTtsConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EdgeTtsConfig")
            .field("ws_url", &self.ws_url.as_str())
            .field("trusted_client_token", &"[REDACTED]")
            .field("sec_ms_gec_version", &self.sec_ms_gec_version)
            .field("timeout_ms", &self.timeout_ms)
            .field("voice", &self.voice)
            .field("language", &self.language)
            .field("speed_percent", &self.speed_percent)
            .field("pitch_hz", &self.pitch_hz)
            .field("preload", &self.preload)
            .finish()
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEdgeTtsConfig {
    #[serde(default = "default_edge_tts_ws_url")]
    ws_url: Url,
    #[serde(default = "default_edge_tts_trusted_client_token")]
    trusted_client_token: String,
    #[serde(default = "default_edge_tts_sec_ms_gec_version")]
    sec_ms_gec_version: String,
    #[serde(default = "default_edge_tts_timeout_ms")]
    timeout_ms: u64,
    #[serde(default = "default_edge_tts_voice")]
    voice: String,
    #[serde(default)]
    language: Option<String>,
    #[serde(default = "default_speed_percent")]
    speed_percent: u16,
    #[serde(default)]
    pitch_hz: i16,
    #[serde(default)]
    preload: bool,
}

impl From<RawEdgeTtsConfig> for EdgeTtsConfig {
    fn from(raw: RawEdgeTtsConfig) -> Self {
        let language = raw.language.unwrap_or_else(|| {
            super::voices::voice_locale(&raw.voice)
                .unwrap_or("vi-VN")
                .to_string()
        });
        Self {
            ws_url: raw.ws_url,
            trusted_client_token: raw.trusted_client_token,
            sec_ms_gec_version: raw.sec_ms_gec_version,
            timeout_ms: raw.timeout_ms,
            voice: raw.voice,
            language,
            speed_percent: raw.speed_percent,
            pitch_hz: raw.pitch_hz,
            preload: raw.preload,
        }
    }
}

fn default_speed_percent() -> u16 {
    DEFAULT_SPEED_PERCENT
}

pub(crate) fn validate_config(
    value: &Value,
) -> Result<String, crate::providers::provider_config::ProviderConfigError> {
    crate::providers::provider_config::canonical::<DesiredEdgeTtsConfig, _>(value, |config| {
        super::voices::is_valid_voice_and_language(&config.voice, &config.language)
            && (MIN_SPEED_PERCENT..=MAX_SPEED_PERCENT).contains(&config.speed_percent)
            && (MIN_PITCH_HZ..=MAX_PITCH_HZ).contains(&config.pitch_hz)
    })
}

pub(crate) fn apply_deployment_config(
    object: &mut serde_json::Map<String, Value>,
    runtime: &crate::config::RuntimeConfig,
) {
    object.insert("ws_url".into(), runtime.edge_tts.ws_url.as_str().into());
    object.insert(
        "trusted_client_token".into(),
        runtime.edge_tts.trusted_client_token.as_str().into(),
    );
    object.insert(
        "sec_ms_gec_version".into(),
        runtime.edge_tts.sec_ms_gec_version.as_str().into(),
    );
    object.insert("timeout_ms".into(), runtime.edge_tts.timeout_ms.into());
}

#[derive(Deserialize, Serialize)]
#[serde(from = "RawDesiredEdgeTtsConfig")]
struct DesiredEdgeTtsConfig {
    voice: String,
    language: String,
    speed_percent: u16,
    pitch_hz: i16,
    preload: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDesiredEdgeTtsConfig {
    #[serde(default = "default_edge_tts_voice")]
    voice: String,
    #[serde(default)]
    language: Option<String>,
    #[serde(default = "default_speed_percent")]
    speed_percent: u16,
    #[serde(default)]
    pitch_hz: i16,
    #[serde(default)]
    preload: bool,
}

impl From<RawDesiredEdgeTtsConfig> for DesiredEdgeTtsConfig {
    fn from(raw: RawDesiredEdgeTtsConfig) -> Self {
        let language = raw.language.unwrap_or_else(|| {
            super::voices::voice_locale(&raw.voice)
                .unwrap_or("vi-VN")
                .to_owned()
        });
        Self {
            voice: raw.voice,
            language,
            speed_percent: raw.speed_percent,
            pitch_hz: raw.pitch_hz,
            preload: raw.preload,
        }
    }
}
