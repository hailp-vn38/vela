use crate::providers::{LlmError, LlmProvider, llm::LlmRequest};
use crate::providers::{
    capabilities::{CapabilityDiscoveryMode, DiscoverySource, ProviderCapabilities},
    descriptor::{ProviderConfigSchema, ProviderDescriptor, ProviderType},
    registry::ProviderAdapterRegistration,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub static DESCRIPTOR: ProviderDescriptor = ProviderDescriptor {
    adapter: "qualification_llm",
    provider_type: ProviderType::Llm,
    display_name: "Qualification LLM",
    description: "Deterministic LLM for Mandatory Qualification.",
    config_schema: ProviderConfigSchema { fields: &[] },
    capabilities: ProviderCapabilities {
        models: None,
        voices: None,
        languages: None,
        streaming: Some(true),
        offline: Some(true),
        tool_calling: Some(false),
        vision: Some(false),
        input_sample_rates: None,
        channels: None,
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
    crate::providers::registry::AdapterFactory::Llm(&FACTORY),
)
.with_config_validator(validate_config);

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DesiredQualificationLlmConfig {}

fn validate_config(
    value: &Value,
) -> Result<String, crate::providers::provider_config::ProviderConfigError> {
    crate::providers::provider_config::canonical::<DesiredQualificationLlmConfig, _>(value, |_| {
        true
    })
}
pub struct QualificationLlm;
impl LlmProvider for QualificationLlm {
    fn supports_tools(&self) -> bool {
        true
    }
    fn adapter(&self) -> &'static str {
        "qualification_llm"
    }
    fn complete(&self, _: &LlmRequest) -> Result<String, LlmError> {
        Ok("qualification response".into())
    }
}

use std::sync::Arc;

use crate::{
    config::LlmInstanceConfig,
    providers::{
        ProviderLoadError,
        factory::{LlmFactory, ProviderBuildContext},
    },
};

#[cfg(feature = "qualification-providers")]
struct QualificationLlmFactory;

impl LlmFactory for QualificationLlmFactory {
    fn adapter(&self) -> &'static str {
        "qualification_llm"
    }
    fn build(
        &self,
        config: &LlmInstanceConfig,
        _context: &ProviderBuildContext,
    ) -> Result<Arc<dyn LlmProvider>, ProviderLoadError> {
        match config {
            LlmInstanceConfig::QualificationLlm(_) => Ok(Arc::new(
                crate::providers::llm::qualification::QualificationLlm,
            )),
            _ => Err(ProviderLoadError::Configuration(
                "qualification LLM received another config".into(),
            )),
        }
    }
}
#[cfg(feature = "qualification-providers")]
static FACTORY: QualificationLlmFactory = QualificationLlmFactory;
