use crate::providers::{
    capabilities::{CapabilityDiscoveryMode, DiscoverySource, ProviderCapabilities},
    descriptor::{ProviderConfigSchema, ProviderDescriptor, ProviderType},
    registry::ProviderAdapterRegistration,
};
use crate::{
    audio::PcmF32Mono,
    providers::{AsrError, AsrEvent, AsrProvider, AsrResult, AsrSession},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub static DESCRIPTOR: ProviderDescriptor = ProviderDescriptor {
    adapter: "qualification_asr",
    provider_type: ProviderType::Asr,
    display_name: "Qualification ASR",
    description: "Deterministic ASR for Mandatory Qualification.",
    config_schema: ProviderConfigSchema { fields: &[] },
    capabilities: ProviderCapabilities {
        models: None,
        voices: None,
        languages: None,
        streaming: Some(false),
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
    crate::providers::registry::AdapterFactory::Asr(&FACTORY),
)
.with_config_validator(validate_config);

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DesiredQualificationAsrConfig {}

fn validate_config(
    value: &Value,
) -> Result<String, crate::providers::provider_config::ProviderConfigError> {
    crate::providers::provider_config::canonical::<DesiredQualificationAsrConfig, _>(value, |_| {
        true
    })
}
pub struct QualificationAsr;
impl AsrProvider for QualificationAsr {
    fn open(&self) -> Result<Box<dyn AsrSession>, AsrError> {
        Ok(Box::new(Session(false)))
    }

    fn adapter(&self) -> &'static str {
        "qualification_asr"
    }
}
struct Session(bool);
impl AsrSession for Session {
    fn push_pcm(&mut self, pcm: &PcmF32Mono) -> Result<Vec<AsrEvent>, AsrError> {
        self.0 |= !pcm.samples().is_empty();
        Ok(Vec::new())
    }
    fn finish(&mut self) -> Result<AsrResult, AsrError> {
        Ok(AsrResult::new(if self.0 {
            "qualification transcript"
        } else {
            ""
        }))
    }
    fn cancel(&mut self) {
        self.0 = false;
    }
    fn reset(&mut self) -> Result<(), AsrError> {
        self.0 = false;
        Ok(())
    }
}

use std::sync::Arc;

use crate::{
    config::{AsrInstanceConfig, RuntimeConfig},
    providers::{ProviderLoadError, factory::AsrFactory},
};

#[cfg(feature = "qualification-providers")]
struct QualificationAsrFactory;
#[cfg(feature = "qualification-providers")]
impl AsrFactory for QualificationAsrFactory {
    fn adapter(&self) -> &'static str {
        "qualification_asr"
    }
    fn model_identity<'a>(&self, _: &'a AsrInstanceConfig) -> Result<&'a str, ProviderLoadError> {
        Err(ProviderLoadError::Configuration(
            "qualification ASR has no model".into(),
        ))
    }
    fn build(
        &self,
        config: &AsrInstanceConfig,
        _: &RuntimeConfig,
        _: usize,
    ) -> Result<Arc<dyn AsrProvider>, ProviderLoadError> {
        match config {
            AsrInstanceConfig::QualificationAsr(_) => Ok(Arc::new(
                crate::providers::asr::qualification::QualificationAsr,
            )),
            _ => Err(ProviderLoadError::Configuration(
                "qualification ASR received another config".into(),
            )),
        }
    }
}
#[cfg(feature = "qualification-providers")]
static FACTORY: QualificationAsrFactory = QualificationAsrFactory;
