use crate::providers::{
    capabilities::{
        CapabilityDiscoveryMode, CapabilitySource, DiscoverySource, ProviderCapabilities,
    },
    chillaudio_task::LANGUAGES,
    descriptor::{ConfigFieldType, ProviderConfigSchema, ProviderDescriptor, ProviderType, field},
    registry::ProviderAdapterRegistration,
};

const FIELDS: &[crate::providers::descriptor::ProviderConfigField] = &[field(
    "language",
    "Language",
    ConfigFieldType::Select,
    true,
    Some(CapabilitySource::Languages),
    None,
    None,
    Some(32),
)];

pub static DESCRIPTOR: ProviderDescriptor = ProviderDescriptor {
    adapter: "chillaudio_task_asr",
    provider_type: ProviderType::Asr,
    display_name: "ChillAudio Task ASR",
    description: "Remote ChillAudio speech recognition over the HTTP task API, without a credential. Each utterance is uploaded once it ends.",
    config_schema: ProviderConfigSchema { fields: FIELDS },
    capabilities: ProviderCapabilities {
        models: None,
        voices: None,
        languages: Some(LANGUAGES),
        streaming: Some(false),
        offline: Some(false),
        tool_calling: None,
        vision: None,
        input_sample_rates: Some(&[16_000]),
        channels: Some(&[1]),
        provider_output_sample_rates: None,
        voice_delivery_sample_rates: None,
    },
    discovery: CapabilityDiscoveryMode {
        models: DiscoverySource::Unsupported,
        voices: DiscoverySource::Unsupported,
        languages: DiscoverySource::Static,
    },
};

pub static REGISTRATION: ProviderAdapterRegistration = ProviderAdapterRegistration::remote(
    &DESCRIPTOR,
    None,
    crate::providers::registry::AdapterFactory::Asr(&super::factory::FACTORY),
)
.with_config_validator(super::config::validate_config);
