//! The provider rows that the retired adapters stored, as the migration reads them. The adapters
//! are gone, so these shapes are frozen here; the migration is the only reader left of them.

use serde::{Deserialize, de::IgnoredAny};
use serde_json::Value;
use url::Url;

use crate::{
    config::defaults::{default_llm_timeout_ms, default_openai_base_url, default_openai_model},
    providers::llm::timeout::TimeoutProfile,
};
use ::llm_gateway::GatewayBinding;

pub(super) const LLM_GATEWAY_ADAPTER: &str = "llm_gateway";
const OPENAI_ADAPTER: &str = "openai";

fn default_gateway_model() -> String {
    "claude-sonnet-4-20250514".to_owned()
}

/// The config of an `llm_gateway` row.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LegacyGatewayConfig {
    pub(super) gateway_binding: GatewayBinding,
    #[serde(default = "default_gateway_model")]
    pub(super) model: String,
    #[serde(default)]
    pub(super) base_url: Option<Url>,
    #[serde(default = "default_llm_timeout_ms")]
    pub(super) timeout_ms: u64,
    #[serde(default)]
    pub(super) timeout_profile: Option<TimeoutProfile>,
    #[serde(default)]
    pub(super) first_byte_ms: Option<u64>,
    #[serde(default)]
    pub(super) idle_ms: Option<u64>,
    #[serde(default)]
    pub(super) max_total_ms: Option<u64>,
    #[serde(default)]
    pub(super) max_tokens: Option<u32>,
    #[serde(default)]
    pub(super) context_limit_tokens: Option<u32>,
    #[serde(default)]
    pub(super) reasoning_effort: Option<String>,
    #[serde(default)]
    pub(super) temperature_percent: Option<u16>,
    #[serde(default)]
    pub(super) tags: Option<Vec<String>>,
    // Kept so deny_unknown_fields still accepts legacy rows that carry account_concurrency.
    #[serde(default)]
    #[allow(dead_code)]
    pub(super) account_concurrency: Option<usize>,
    // Accepted so a legacy row that still carries browser settings parses; gateway models have none.
    #[serde(default)]
    #[allow(dead_code)]
    pub(super) cdp_port: Option<u16>,
    #[serde(default)]
    #[allow(dead_code)]
    pub(super) headless: Option<bool>,
}

/// The config of an `openai` row that carries a `gateway_binding`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LegacyOpenAiConfig {
    // Accepted so a legacy row still parses. The gateway holds the credentials, and `legacy`
    // reads whether a base URL was set from the raw JSON.
    #[serde(default)]
    #[allow(dead_code)]
    pub(super) api_key: Option<IgnoredAny>,
    #[serde(default = "default_openai_base_url")]
    #[allow(dead_code)]
    pub(super) base_url: Url,
    #[serde(default = "default_openai_model")]
    pub(super) model: String,
    #[serde(default = "default_llm_timeout_ms")]
    pub(super) timeout_ms: u64,
    #[serde(default)]
    pub(super) timeout_profile: Option<TimeoutProfile>,
    #[serde(default)]
    pub(super) first_byte_ms: Option<u64>,
    #[serde(default)]
    pub(super) idle_ms: Option<u64>,
    #[serde(default)]
    pub(super) max_total_ms: Option<u64>,
    #[serde(default)]
    pub(super) max_tokens: Option<u32>,
    #[serde(default)]
    pub(super) context_limit_tokens: Option<u32>,
    #[serde(default)]
    pub(super) reasoning_effort: Option<String>,
    #[serde(default)]
    pub(super) temperature_percent: Option<u16>,
    #[serde(default)]
    pub(super) tags: Option<Vec<String>>,
    #[serde(default)]
    pub(super) gateway_binding: Option<GatewayBinding>,
}

/// True when a row delegated its credentials to the retired gateway: an `llm_gateway` row, or an
/// `openai` row whose config has a non-blank `gateway_binding`.
pub(super) fn delegates_credentials_to_gateway(adapter: &str, config: &Value) -> bool {
    adapter == LLM_GATEWAY_ADAPTER
        || (adapter == OPENAI_ADAPTER
            && config
                .get("gateway_binding")
                .and_then(Value::as_str)
                .is_some_and(|binding| !binding.trim().is_empty()))
}
