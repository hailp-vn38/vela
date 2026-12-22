use crate::config::defaults::{
    default_asr_threads, default_bambu_model, default_bambu_speed_percent, default_bambu_voice,
    default_vietnamese_language,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::assets::is_voice;

pub const MODEL_ID: &str = "bambu_breeze_v1";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BambuOnnxConfig {
    #[serde(default = "default_bambu_model")]
    #[serde(skip_serializing)]
    pub model: String,
    #[serde(default = "default_asr_threads")]
    #[serde(skip_serializing)]
    pub num_threads: i32,
    #[serde(default = "default_bambu_voice")]
    pub voice: String,
    #[serde(default = "default_vietnamese_language")]
    pub language: String,
    #[serde(default = "default_bambu_speed_percent")]
    pub speed_percent: u16,
    #[serde(default)]
    pub preload: bool,
}

impl Default for BambuOnnxConfig {
    fn default() -> Self {
        Self {
            model: default_bambu_model(),
            num_threads: default_asr_threads(),
            voice: default_bambu_voice(),
            language: default_vietnamese_language(),
            speed_percent: default_bambu_speed_percent(),
            preload: false,
        }
    }
}

impl BambuOnnxConfig {
    pub fn valid_selection(&self) -> bool {
        self.model == MODEL_ID
            && self.language == "vi-VN"
            && (1..=128).contains(&self.num_threads)
            && (50..=200).contains(&self.speed_percent)
            && is_voice(&self.voice)
    }
}

pub(crate) fn validate_config(
    value: &Value,
) -> Result<String, crate::providers::provider_config::ProviderConfigError> {
    crate::providers::provider_config::canonical::<DesiredBambuConfig, _>(value, |config| {
        is_voice(&config.voice)
            && config.language == "vi-VN"
            && (50..=200).contains(&config.speed_percent)
    })
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DesiredBambuConfig {
    voice: String,
    #[serde(default = "default_vietnamese_language")]
    language: String,
    #[serde(default = "default_bambu_speed_percent")]
    speed_percent: u16,
    #[serde(default)]
    preload: bool,
}
