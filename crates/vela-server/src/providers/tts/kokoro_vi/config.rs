use crate::config::defaults::{
    default_asr_threads, default_kokoro_vi_model, default_kokoro_vi_speed_percent,
    default_kokoro_vi_voice, default_vietnamese_language,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KokoroViOnnxConfig {
    #[serde(default = "default_kokoro_vi_model")]
    #[serde(skip_serializing)]
    pub model: String,
    #[serde(default = "default_asr_threads")]
    #[serde(skip_serializing)]
    pub num_threads: i32,
    #[serde(default = "default_kokoro_vi_voice")]
    pub voice: String,
    #[serde(default = "default_vietnamese_language")]
    pub language: String,
    #[serde(default = "default_kokoro_vi_speed_percent")]
    pub speed_percent: u16,
    #[serde(default)]
    pub preload: bool,
}

impl Default for KokoroViOnnxConfig {
    fn default() -> Self {
        Self {
            model: default_kokoro_vi_model(),
            num_threads: default_asr_threads(),
            voice: default_kokoro_vi_voice(),
            language: default_vietnamese_language(),
            speed_percent: default_kokoro_vi_speed_percent(),
            preload: false,
        }
    }
}

impl KokoroViOnnxConfig {
    pub(crate) fn valid_selection(&self) -> bool {
        self.model == "kokoro_vi_contextbox"
            && self.language == "vi-VN"
            && (1..=128).contains(&self.num_threads)
            && (50..=200).contains(&self.speed_percent)
            && KOKORO_VI_VOICES.contains(&self.voice.as_str())
    }
}

pub(crate) fn validate_config(
    value: &Value,
) -> Result<String, crate::providers::provider_config::ProviderConfigError> {
    crate::providers::provider_config::canonical::<DesiredKokoroViConfig, _>(value, |config| {
        super::descriptor::DESCRIPTOR
            .capabilities
            .voices
            .is_some_and(|voices| voices.iter().any(|voice| voice.id == config.voice))
            && config.language == "vi-VN"
            && (50..=200).contains(&config.speed_percent)
    })
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DesiredKokoroViConfig {
    voice: String,
    #[serde(default = "default_vietnamese_language")]
    language: String,
    #[serde(default = "default_kokoro_vi_speed_percent")]
    speed_percent: u16,
    #[serde(default)]
    preload: bool,
}

const KOKORO_VI_VOICES: &[&str] = &[
    "diem_trinh",
    "hung_thinh",
    "mai_linh",
    "mai_loan",
    "manh_dung",
    "my_yen",
    "ngoc_huyen",
    "phat_tai",
    "thanh_dat",
    "thuc_trinh",
    "tuan_ngoc",
    "storyvert",
    "duc_an",
    "duc_duy",
];
