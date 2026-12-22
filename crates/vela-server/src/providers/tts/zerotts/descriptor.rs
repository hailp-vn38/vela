use super::assets;
use crate::providers::{
    capabilities::{
        CapabilityDiscoveryMode, CapabilitySource, DiscoverySource, LanguageOption, ModelOption,
        ProviderCapabilities, VoiceOption,
    },
    descriptor::{
        ConfigFieldType, ProviderConfigField, ProviderConfigSchema, ProviderDescriptor,
        ProviderType, field,
    },
    inspector::{
        BootstrapCapabilityInspector, DiscoveredCapabilities, ProviderInspectError,
        validate_model_selection,
    },
    registry::ProviderAdapterRegistration,
    tts::{TtsAdapterRules, TtsSelection},
};
use serde_json::Value;
const MODEL_ID: &str = super::local::MODEL_ID;
const MODELS: &[ModelOption] = &[ModelOption {
    id: MODEL_ID,
    name: "ZeroTTS Default",
    description: None,
}];
const VIETNAMESE: &[LanguageOption] = &[LanguageOption {
    id: "vi-VN",
    name: "Vietnamese",
}];
/// Voice metadata is projected from the asset catalog, so a voice the Admin API advertises is
/// exactly a voice the provider has on disk. Built at compile time to keep the descriptor a plain
/// static; there is no second list to keep in step.
const fn voice_options() -> [VoiceOption; assets::VOICES.len()] {
    let mut options = [VoiceOption {
        id: "",
        name: "",
        languages: &[],
        model: None,
    }; assets::VOICES.len()];
    let mut index = 0;
    while index < assets::VOICES.len() {
        let voice = &assets::VOICES[index];
        options[index] = VoiceOption {
            id: voice.id,
            name: voice.name,
            languages: &["vi-VN"],
            model: Some(MODEL_ID),
        };
        index += 1;
    }
    options
}

const VOICES: &[VoiceOption] = &voice_options();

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
        true,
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
    ProviderConfigField {
        key: "delivery_mode",
        label: "Delivery mode",
        field_type: ConfigFieldType::Select,
        required: false,
        nullable: false,
        enum_source: None,
        enum_values: Some(&["stream", "file"]),
        minimum: None,
        maximum: None,
        max_length: None,
        description: None,
    },
];
pub static DESCRIPTOR: ProviderDescriptor = ProviderDescriptor {
    adapter: "zerotts_onnx",
    provider_type: ProviderType::Tts,
    display_name: "ZeroTTS",
    description: "Local streaming Vietnamese text to speech.",
    config_schema: ProviderConfigSchema { fields: FIELDS },
    capabilities: ProviderCapabilities {
        models: Some(MODELS),
        voices: Some(VOICES),
        languages: Some(VIETNAMESE),
        streaming: Some(true),
        offline: Some(true),
        tool_calling: None,
        vision: None,
        input_sample_rates: None,
        channels: Some(&[1]),
        provider_output_sample_rates: Some(&[48_000]),
        voice_delivery_sample_rates: Some(&[24_000]),
    },
    discovery: CapabilityDiscoveryMode {
        models: DiscoverySource::Static,
        voices: DiscoverySource::Static,
        languages: DiscoverySource::Static,
    },
};
struct Inspector;
impl BootstrapCapabilityInspector for Inspector {
    fn inspect(&self, selection: &Value) -> Result<DiscoveredCapabilities, ProviderInspectError> {
        validate_model_selection(selection, MODEL_ID)?;
        Ok(DiscoveredCapabilities {
            models: MODELS,
            voices: VOICES,
            languages: VIETNAMESE,
        })
    }
}
static INSPECTOR: Inspector = Inspector;
struct TtsRules;
static TTS_RULES: TtsRules = TtsRules;

impl TtsAdapterRules for TtsRules {
    fn binding(&self, config_json: &str) -> Option<TtsSelection> {
        let configuration: crate::config::ZeroTtsOnnxConfig =
            serde_json::from_str(config_json).ok()?;
        let voice = configuration.voice.trim();
        let language = configuration.language.trim();
        let supported = DESCRIPTOR
            .capabilities
            .voices
            .is_some_and(|voices| voices.iter().any(|candidate| candidate.id == voice));
        if voice.is_empty() || language != "vi-VN" || !supported {
            return None;
        }
        Some(TtsSelection::Voice {
            voice: voice.into(),
            language: language.into(),
        })
    }

    fn validates_effective_selection(&self) -> bool {
        true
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

pub static REGISTRATION: ProviderAdapterRegistration = ProviderAdapterRegistration::local(
    &DESCRIPTOR,
    Some(&INSPECTOR),
    crate::providers::registry::LocalAdapterRegistration::new(
        assets::ASSETS,
        super::local::LOCAL_RUNTIME,
        super::local::MODEL_ID,
        super::local::DEFAULT_THREADS,
        // 2 workers: 2210 MiB at warmup (macOS footprint), 2665 MiB RSS in a streaming smoke test.
        crate::providers::registry::mebibytes(1536),
    )
    .on_onnx_runtime(),
    crate::providers::registry::AdapterFactory::Tts(&super::factory::FACTORY),
)
.with_config_validator(super::config::validate_config)
.with_tts(&TTS_RULES);
