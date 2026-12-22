use crate::config::TransducerDecodingMethod;
use crate::config::defaults::{
    default_gipformer_decoding_method, default_gipformer_max_active_paths, default_gipformer_model,
    default_gipformer_threads, default_vietnamese_language,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GipformerSherpaOfflineConfig {
    #[serde(default = "default_gipformer_model", skip_serializing)]
    pub model: String,
    #[serde(default = "default_vietnamese_language")]
    pub language: String,
    #[serde(default = "default_gipformer_threads")]
    #[serde(skip_serializing)]
    pub num_threads: i32,
    #[serde(default = "default_gipformer_decoding_method")]
    pub decoding_method: TransducerDecodingMethod,
    #[serde(default = "default_gipformer_max_active_paths")]
    pub max_active_paths: i32,
}
impl Default for GipformerSherpaOfflineConfig {
    fn default() -> Self {
        Self {
            model: default_gipformer_model(),
            language: default_vietnamese_language(),
            num_threads: default_gipformer_threads(),
            decoding_method: default_gipformer_decoding_method(),
            max_active_paths: default_gipformer_max_active_paths(),
        }
    }
}

pub(crate) fn validate_config(
    value: &Value,
) -> Result<String, crate::providers::provider_config::ProviderConfigError> {
    crate::providers::provider_config::canonical::<DesiredGipformerConfig, _>(value, |config| {
        config.language == "vi-VN" && (1..=10_000).contains(&config.max_active_paths)
    })
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DesiredGipformerConfig {
    #[serde(default = "default_vietnamese_language")]
    language: String,
    #[serde(default = "default_desired_decoding_method")]
    decoding_method: TransducerDecodingMethod,
    #[serde(default = "default_desired_max_active_paths")]
    max_active_paths: i32,
}

fn default_desired_decoding_method() -> TransducerDecodingMethod {
    TransducerDecodingMethod::ModifiedBeamSearch
}

fn default_desired_max_active_paths() -> i32 {
    4
}
