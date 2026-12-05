use crate::providers::{
    capabilities::{
        CapabilityDiscoveryMode, CapabilitySource, DiscoverySource, ProviderCapabilities,
    },
    chillaudio_task::{
        LANGUAGES,
        voices::{self, VOICES},
    },
    descriptor::{
        ConfigFieldType, ProviderConfigField, ProviderConfigSchema, ProviderDescriptor,
        ProviderType, field,
    },
    registry::ProviderAdapterRegistration,
    tts::{TtsAdapterRules, TtsSelection},
};

const FIELDS: &[ProviderConfigField] = &[
    field(
        "language",
        "Language",
        ConfigFieldType::Select,
        false,
        Some(CapabilitySource::Languages),
        None,
        None,
        Some(32),
    ),
    field(
        "voice",
        "Voice",
        ConfigFieldType::Select,
        true,
        Some(CapabilitySource::Voices),
        None,
        None,
        Some(128),
    ),
    field(
        "preload",
        "Preload",
        ConfigFieldType::Boolean,
        false,
        None,
        None,
        None,
        None,
    ),
];

pub static DESCRIPTOR: ProviderDescriptor = ProviderDescriptor {
    adapter: "chillaudio_task_tts",
    provider_type: ProviderType::Tts,
    display_name: "ChillAudio Task TTS",
    description: "Remote ChillAudio text to speech over the HTTP task API, without a credential. 127 voices in 10 languages.",
    config_schema: ProviderConfigSchema { fields: FIELDS },
    capabilities: ProviderCapabilities {
        models: None,
        voices: Some(VOICES),
        languages: Some(LANGUAGES),
        streaming: Some(false),
        offline: Some(false),
        tool_calling: None,
        vision: None,
        input_sample_rates: None,
        channels: None,
        provider_output_sample_rates: None,
        voice_delivery_sample_rates: None,
    },
    discovery: CapabilityDiscoveryMode {
        models: DiscoverySource::Unsupported,
        voices: DiscoverySource::Static,
        languages: DiscoverySource::Static,
    },
};

struct TtsRules;
static TTS_RULES: TtsRules = TtsRules;

impl TtsAdapterRules for TtsRules {
    fn binding(&self, config_json: &str) -> Option<TtsSelection> {
        let configuration: super::config::ChillAudioTaskTtsConfig =
            serde_json::from_str(config_json).ok()?;
        let language = configuration.effective_language()?;
        Some(TtsSelection::Voice {
            voice: configuration.voice,
            language: language.to_owned(),
        })
    }

    fn diagnostic_language(&self, voice: &str) -> Option<&'static str> {
        voices::find(voice).map(|voice| voice.language)
    }

    fn voice_catalog(
        &self,
        model_or_voice_spec: Option<&str>,
        runtime_default_voice: Option<&str>,
    ) -> crate::providers::tts::voice_catalog::VoiceCatalog {
        super::voice_catalog::catalog(model_or_voice_spec, runtime_default_voice)
    }

    fn match_voice(
        &self,
        _model_or_voice_spec: Option<&str>,
        _runtime_default_voice: Option<&str>,
        candidate: &str,
    ) -> Option<(String, crate::providers::tts::voice_catalog::VoiceGender)> {
        super::voice_catalog::match_voice(candidate)
    }
}

pub static REGISTRATION: ProviderAdapterRegistration = ProviderAdapterRegistration::remote(
    &DESCRIPTOR,
    None,
    crate::providers::registry::AdapterFactory::Tts(&super::factory::FACTORY),
)
.with_config_validator(super::config::validate_config)
.with_tts(&TTS_RULES);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_voice_language_is_listed() {
        for voice in voices::TASK_VOICES {
            assert!(
                LANGUAGES
                    .iter()
                    .any(|language| language.id == voice.language),
                "{} uses unlisted language {}",
                voice.id,
                voice.language
            );
        }
    }
}
