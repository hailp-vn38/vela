use crate::providers::{VadError, VadInput, VadProbability, VadProvider, VadSession};
use crate::providers::{
    capabilities::{CapabilityDiscoveryMode, DiscoverySource, ProviderCapabilities},
    descriptor::{ProviderConfigSchema, ProviderDescriptor, ProviderType},
    registry::ProviderAdapterRegistration,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub static DESCRIPTOR: ProviderDescriptor = ProviderDescriptor {
    adapter: "qualification_vad",
    provider_type: ProviderType::Vad,
    display_name: "Qualification VAD",
    description: "Deterministic VAD for Mandatory Qualification.",
    config_schema: ProviderConfigSchema { fields: &[] },
    capabilities: ProviderCapabilities {
        models: None,
        voices: None,
        languages: None,
        streaming: Some(true),
        offline: Some(true),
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
        languages: DiscoverySource::Unsupported,
    },
};
pub static REGISTRATION: ProviderAdapterRegistration = ProviderAdapterRegistration::remote(
    &DESCRIPTOR,
    None,
    crate::providers::registry::AdapterFactory::Vad(&FACTORY),
)
.with_config_validator(validate_config);

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DesiredQualificationVadConfig {}

fn validate_config(
    value: &Value,
) -> Result<String, crate::providers::provider_config::ProviderConfigError> {
    crate::providers::provider_config::canonical::<DesiredQualificationVadConfig, _>(value, |_| {
        true
    })
}

pub struct QualificationVad;
impl VadProvider for QualificationVad {
    fn open(&self) -> Result<Box<dyn VadSession>, VadError> {
        Ok(Box::new(Session))
    }
    fn adapter(&self) -> &'static str {
        "qualification_vad"
    }
}
struct Session;
impl VadSession for Session {
    fn push(&mut self, input: VadInput) -> Result<VadProbability, VadError> {
        if input.pcm.len() != 512 {
            return Err(VadError::Failed(
                "qualification VAD requires 512 samples".into(),
            ));
        }
        Ok(VadProbability {
            start_sample: input.start_sample,
            end_sample: input.start_sample + 512,
            probability: if input.pcm.iter().any(|sample| *sample != 0.0) {
                1.0
            } else {
                0.0
            },
        })
    }
    fn reset(&mut self) -> Result<(), VadError> {
        Ok(())
    }
}

use std::sync::Arc;

use crate::{
    config::{RuntimeConfig, VadInstanceConfig},
    providers::{ProviderLoadError, factory::VadFactory},
};

#[cfg(feature = "qualification-providers")]
struct QualificationVadFactory;

#[cfg(feature = "qualification-providers")]
impl VadFactory for QualificationVadFactory {
    fn adapter(&self) -> &'static str {
        "qualification_vad"
    }
    fn model_identity<'a>(&self, _: &'a VadInstanceConfig) -> Result<&'a str, ProviderLoadError> {
        Err(ProviderLoadError::Configuration(
            "qualification VAD has no model".into(),
        ))
    }
    fn build(
        &self,
        config: &VadInstanceConfig,
        _: &RuntimeConfig,
    ) -> Result<Arc<dyn VadProvider>, ProviderLoadError> {
        match config {
            VadInstanceConfig::QualificationVad(_) => Ok(Arc::new(
                crate::providers::vad::qualification::QualificationVad,
            )),
            _ => Err(ProviderLoadError::Configuration(
                "qualification VAD received another config".into(),
            )),
        }
    }
}
#[cfg(feature = "qualification-providers")]
static FACTORY: QualificationVadFactory = QualificationVadFactory;
