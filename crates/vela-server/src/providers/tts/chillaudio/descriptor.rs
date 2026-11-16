use crate::providers::{
    capabilities::{
        CapabilityDiscoveryMode, CapabilitySource, DiscoverySource, LanguageOption,
        ProviderCapabilities, VoiceOption,
    },
    descriptor::{
        ConfigFieldType, ProviderConfigField, ProviderConfigSchema, ProviderDescriptor,
        ProviderType, field,
    },
    registry::ProviderAdapterRegistration,
    tts::{TtsAdapterRules, TtsSelection},
};
pub(crate) const VOICES: &[VoiceOption] = &[
    VoiceOption {
        id: "BV421_vivn_streaming",
        name: "Nu nhe nhang",
        languages: &["vi"],
        model: None,
    },
    VoiceOption {
        id: "vi_female_huong",
        name: "Nu tram am",
        languages: &["vi"],
        model: None,
    },
    VoiceOption {
        id: "BV074_streaming",
        name: "Nu ca tinh",
        languages: &["vi"],
        model: None,
    },
    VoiceOption {
        id: "BV075_streaming",
        name: "Nam am ap",
        languages: &["vi"],
        model: None,
    },
];
const LANGUAGES: &[LanguageOption] = &[LanguageOption {
    id: "vi",
    name: "Vietnamese",
}];
const FIELDS: &[ProviderConfigField] = &[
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
    adapter: "chillaudio_ws",
    provider_type: ProviderType::Tts,
    display_name: "ChillAudio WebSocket",
    description: "Remote ChillAudio text to speech over WebSocket.",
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
    fn binding(&self, _config_json: &str) -> Option<TtsSelection> {
        Some(TtsSelection::Default)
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
.with_credential()
.with_health_probe(crate::providers::registry::HealthProbe::Remote(
    crate::providers::health_probes::chillaudio_health,
))
.with_config_validator(super::config::validate_config)
.with_deployment_config(super::config::apply_deployment_config)
.with_tts(&TTS_RULES);
