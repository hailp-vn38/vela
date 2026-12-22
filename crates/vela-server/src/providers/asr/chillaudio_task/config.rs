use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::providers::chillaudio_task::LANGUAGES;

/// Model identity reported for this remote adapter, which has no local model.
pub(crate) const MODEL_ID: &str = "chillaudio_task";

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ChillAudioTaskAsrConfig {
    #[serde(default = "default_language")]
    pub language: String,
}

fn default_language() -> String {
    "vi-VN".into()
}

impl ChillAudioTaskAsrConfig {
    pub(crate) fn valid_selection(&self) -> bool {
        LANGUAGES
            .iter()
            .any(|language| language.id == self.language)
    }
}

pub(crate) fn validate_config(
    value: &Value,
) -> Result<String, crate::providers::provider_config::ProviderConfigError> {
    crate::providers::provider_config::canonical::<ChillAudioTaskAsrConfig, _>(
        value,
        ChillAudioTaskAsrConfig::valid_selection,
    )
}
