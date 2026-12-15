//! The call settings of one `gateway:` model, as the providers read them on each call. A row of
//! `llm_gateway_models` becomes one of these in `gateway_model::gateway_model_config`.

use orchestrator::RequestLimits;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::{
    config::defaults::default_llm_timeout_ms,
    providers::llm::{
        timeout::{CustomLimits, TimeoutProfile, resolve, valid_timeout_bounds},
        valid_generation_bounds, valid_llm_tags,
    },
};
use ::llm_gateway::{GatewayBinding, GatewayVendor};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GatewayModelConfig {
    pub binding: GatewayBinding,
    pub model: String,
    /// Test seam for the upstream endpoint. It is never read from or written to a stored config,
    /// so a production model has no base URL.
    #[serde(skip)]
    pub base_url: Option<Url>,
    #[serde(default = "default_llm_timeout_ms")]
    pub timeout_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_profile: Option<TimeoutProfile>,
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
    /// Maximum concurrent browser tabs per Muse account (1..=8, default: 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_concurrency: Option<usize>,
}

impl GatewayModelConfig {
    pub fn default_timeout_profile(&self) -> TimeoutProfile {
        match &self.binding {
            GatewayBinding::Pool(vendor) => vendor_default_timeout_profile(*vendor),
            GatewayBinding::Account(_) => TimeoutProfile::Standard,
        }
    }

    pub fn resolved_limits(&self) -> RequestLimits {
        resolve(
            Some(
                self.timeout_profile
                    .unwrap_or_else(|| self.default_timeout_profile()),
            ),
            CustomLimits {
                first_byte_ms: self.first_byte_ms,
                idle_ms: self.idle_ms,
                max_total_ms: self.max_total_ms,
            },
            self.timeout_ms,
        )
    }

    pub fn valid(&self) -> bool {
        let model_trimmed = self.model.trim();
        let valid_url = self
            .base_url
            .as_ref()
            .is_none_or(|u| matches!(u.scheme(), "http" | "https"));
        valid_url
            && !model_trimmed.is_empty()
            && model_trimmed.len() <= 256
            && (1_000..=600_000).contains(&self.timeout_ms)
            && valid_timeout_bounds(
                Some(
                    self.timeout_profile
                        .unwrap_or_else(|| self.default_timeout_profile()),
                ),
                CustomLimits {
                    first_byte_ms: self.first_byte_ms,
                    idle_ms: self.idle_ms,
                    max_total_ms: self.max_total_ms,
                },
                self.timeout_ms,
            )
            && self
                .account_concurrency
                .is_none_or(|c| (1..=8).contains(&c))
            && valid_generation_bounds(
                self.max_tokens,
                self.context_limit_tokens,
                self.reasoning_effort.as_deref(),
                self.temperature_percent,
            )
            && valid_llm_tags(self.tags.as_deref())
    }
}

#[cfg(test)]
#[path = "gateway_model_config_tests.rs"]
mod tests;

/// The timeout profile a gateway model of `vendor` uses when its row names none. A Muse call runs
/// a whole browser task, so it gets the agentic limits.
pub(crate) fn vendor_default_timeout_profile(vendor: GatewayVendor) -> TimeoutProfile {
    if vendor == GatewayVendor::Muse {
        TimeoutProfile::Agentic
    } else {
        TimeoutProfile::Standard
    }
}
