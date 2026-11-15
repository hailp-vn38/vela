use crate::config::{
    SecretString,
    defaults::{default_llm_timeout_ms, default_openai_base_url, default_openai_model},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OpenAiConfig {
    #[serde(default)]
    #[serde(skip_serializing)]
    pub api_key: SecretString,
    #[serde(default = "default_openai_base_url")]
    pub base_url: Url,
    #[serde(default = "default_openai_model")]
    pub model: String,
    #[serde(default = "default_llm_timeout_ms")]
    pub timeout_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_profile: Option<crate::providers::llm::gateway::TimeoutProfile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_byte_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_total_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_limit_tokens: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature_percent: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gateway_binding: Option<crate::services::llm_gateway::GatewayBinding>,
}

impl Default for OpenAiConfig {
    fn default() -> Self {
        Self {
            api_key: SecretString(String::new()),
            base_url: default_openai_base_url(),
            model: default_openai_model(),
            timeout_ms: default_llm_timeout_ms(),
            timeout_profile: None,
            first_byte_ms: None,
            idle_ms: None,
            max_total_ms: None,
            max_tokens: None,
            context_limit_tokens: None,
            reasoning_effort: None,
            temperature_percent: None,
            tags: None,
            gateway_binding: None,
        }
    }
}

pub(crate) fn validate_config(
    value: &Value,
) -> Result<String, crate::database::provider_config::ProviderConfigError> {
    crate::database::provider_config::canonical::<DesiredOpenAiConfig, _>(value, |config| {
        matches!(config.base_url.scheme(), "http" | "https")
            && !config.model.is_empty()
            && config.model.len() <= 256
            && (1..=600_000).contains(&config.timeout_ms)
            && crate::providers::llm::gateway::valid_timeout_bounds(
                config.timeout_profile,
                crate::providers::llm::gateway::CustomLimits {
                    first_byte_ms: config.first_byte_ms,
                    idle_ms: config.idle_ms,
                    max_total_ms: config.max_total_ms,
                },
                config.timeout_ms,
            )
            && crate::providers::llm::valid_generation_bounds(
                config.max_tokens,
                config.context_limit_tokens,
                config.reasoning_effort.as_deref(),
                config.temperature_percent,
            )
            && crate::providers::llm::valid_llm_tags(config.tags.as_deref())
    })
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DesiredOpenAiConfig {
    #[serde(default = "crate::config::defaults::default_openai_base_url")]
    base_url: Url,
    model: String,
    #[serde(default = "desired_timeout_ms")]
    timeout_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    timeout_profile: Option<crate::providers::llm::gateway::TimeoutProfile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    first_byte_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    idle_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max_total_ms: Option<u64>,
    #[serde(default)]
    max_tokens: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    context_limit_tokens: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    temperature_percent: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tags: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    gateway_binding: Option<crate::services::llm_gateway::GatewayBinding>,
}

fn desired_timeout_ms() -> u64 {
    30_000
}
