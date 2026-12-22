use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::providers::chillaudio_task::voices;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ChillAudioTaskTtsConfig {
    #[serde(default = "default_voice")]
    pub voice: String,
    /// BCP 47 language of `voice`. Defaults to the voice's own language.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default)]
    pub preload: bool,
}

fn default_voice() -> String {
    "BV421_vivn_streaming".into()
}

impl ChillAudioTaskTtsConfig {
    pub(crate) fn effective_language(&self) -> Option<&'static str> {
        let voice = voices::find(&self.voice)?;
        match self.language.as_deref() {
            None => Some(voice.language),
            Some(language) if language == voice.language => Some(voice.language),
            Some(_) => None,
        }
    }

    pub(crate) fn valid_selection(&self) -> bool {
        self.effective_language().is_some()
    }
}

pub(crate) fn validate_config(
    value: &Value,
) -> Result<String, crate::providers::provider_config::ProviderConfigError> {
    crate::providers::provider_config::canonical::<ChillAudioTaskTtsConfig, _>(
        value,
        ChillAudioTaskTtsConfig::valid_selection,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_defaults_to_the_voice_language_and_must_match_it() {
        let config: ChillAudioTaskTtsConfig =
            serde_json::from_value(serde_json::json!({"voice": "en_us_002"})).unwrap();
        assert_eq!(config.effective_language(), Some("en-US"));
        let mismatched: ChillAudioTaskTtsConfig =
            serde_json::from_value(serde_json::json!({"voice": "en_us_002", "language": "vi-VN"}))
                .unwrap();
        assert!(!mismatched.valid_selection());
        let unknown: ChillAudioTaskTtsConfig =
            serde_json::from_value(serde_json::json!({"voice": "missing"})).unwrap();
        assert!(!unknown.valid_selection());
    }
}
