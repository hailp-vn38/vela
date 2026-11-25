use std::time::Duration;

use orchestrator_agent_rs::RequestLimits;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use crate::{
    config::defaults::default_llm_timeout_ms,
    providers::llm::{valid_generation_bounds, valid_llm_tags},
    services::llm_gateway::{GatewayBinding, GatewayVendor},
};

pub const ADAPTER_NAME: &str = "llm_gateway";

/// True when a provider row delegates credentials to the LLM Gateway instead of holding its own
/// secret: the `llm_gateway` adapter always does, and an `openai` row does when its config carries
/// a non-blank `gateway_binding`. Every call site must share this rule so a row cannot delegate in
/// one layer while another layer still demands a secret.
pub fn delegates_credentials_to_gateway(adapter: &str, config: &Value) -> bool {
    adapter == ADAPTER_NAME
        || (adapter == "openai"
            && config
                .get("gateway_binding")
                .and_then(Value::as_str)
                .is_some_and(|binding| !binding.trim().is_empty()))
}
pub const TIMEOUT_PROFILES: &[&str] = &["interactive", "standard", "agentic", "custom"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeoutProfile {
    Interactive,
    Standard,
    Agentic,
    Custom,
}

impl TimeoutProfile {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "interactive" => Some(Self::Interactive),
            "standard" => Some(Self::Standard),
            "agentic" => Some(Self::Agentic),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Interactive => "interactive",
            Self::Standard => "standard",
            Self::Agentic => "agentic",
            Self::Custom => "custom",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CustomLimits {
    pub first_byte_ms: Option<u64>,
    pub idle_ms: Option<u64>,
    pub max_total_ms: Option<u64>,
}

pub fn resolve(
    profile: Option<TimeoutProfile>,
    custom: CustomLimits,
    legacy_timeout_ms: u64,
) -> RequestLimits {
    let (base_first_byte_ms, base_idle_ms, base_max_total_ms, fast_retries) = match profile {
        Some(TimeoutProfile::Interactive) => (30_000, 30_000, 120_000, 2),
        Some(TimeoutProfile::Agentic) => (180_000, 180_000, 1_800_000, 1),
        Some(TimeoutProfile::Standard) | Some(TimeoutProfile::Custom) | None => {
            (120_000, 90_000, 600_000, 2)
        }
    };
    let first_byte_ms = custom.first_byte_ms.unwrap_or(base_first_byte_ms);
    let idle_ms = custom.idle_ms.unwrap_or(base_idle_ms);
    let max_total_ms = custom
        .max_total_ms
        .unwrap_or_else(|| base_max_total_ms.max(legacy_timeout_ms));
    RequestLimits {
        first_byte: Duration::from_millis(first_byte_ms),
        idle: Duration::from_millis(idle_ms),
        max_total: Duration::from_millis(max_total_ms),
        fast_retries,
    }
}

pub fn valid_timeout_bounds(
    profile: Option<TimeoutProfile>,
    custom: CustomLimits,
    legacy_timeout_ms: u64,
) -> bool {
    let valid_first = custom
        .first_byte_ms
        .is_none_or(|v| (1_000..=3_600_000).contains(&v));
    let valid_idle = custom
        .idle_ms
        .is_none_or(|v| (1_000..=3_600_000).contains(&v));
    let valid_total = custom
        .max_total_ms
        .is_none_or(|v| (1_000..=7_200_000).contains(&v));
    if !valid_first || !valid_idle || !valid_total {
        return false;
    }
    let resolved = resolve(profile, custom, legacy_timeout_ms);
    resolved.idle <= resolved.max_total
}

fn default_gateway_model() -> String {
    "claude-sonnet-4-20250514".to_owned()
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LlmGatewayConfig {
    pub gateway_binding: GatewayBinding,
    #[serde(default = "default_gateway_model")]
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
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
    /// Legacy config_json fields retained only until stored configs have been rewritten without
    /// them; remove these fields in the follow-up step after that rewrite is complete.
    #[serde(default, skip_serializing)]
    pub cdp_port: Option<u16>,
    #[serde(default, skip_serializing)]
    pub headless: Option<bool>,
}

impl LlmGatewayConfig {
    /// Removes endpoint values that represented a vendor default or a legacy vendor endpoint.
    /// These values were historically corrected at request time based on the selected lease.
    /// Keeping them as `None` makes the vendor's current default the single runtime source.
    ///
    /// A pool binding names its vendor, so it is normalized exactly. An account binding's vendor is
    /// only known once the provider is built, so here only the vendor-independent rule applies and
    /// [`Self::normalize_endpoint_for`] finishes the job with the real vendor.
    pub fn normalize_endpoint(&mut self) {
        let selected_vendor = match &self.gateway_binding {
            GatewayBinding::Pool(vendor) => Some(*vendor),
            GatewayBinding::Account(_) => None,
        };
        self.normalize_endpoint_with(selected_vendor);
    }

    /// Normalizes against the vendor the provider is actually bound to.
    pub(crate) fn normalize_endpoint_for(&mut self, vendor: GatewayVendor) {
        self.normalize_endpoint_with(Some(vendor));
    }

    fn normalize_endpoint_with(&mut self, selected_vendor: Option<GatewayVendor>) {
        let Some(base_url) = self.base_url.as_ref() else {
            return;
        };
        let endpoint = base_url.as_str().trim_end_matches('/');
        let is_other_vendor_default = GatewayVendor::ALL.iter().any(|vendor| {
            Some(*vendor) != selected_vendor
                && vendor.default_base_url().trim_end_matches('/') == endpoint
        });
        let is_openai_legacy_url = matches!(
            endpoint,
            "https://api.openai.com/v1" | "https://api.openai.com"
        );
        let is_gemini_legacy_url = matches!(
            endpoint,
            "https://generativelanguage.googleapis.com/v1beta/openai"
                | "https://generativelanguage.googleapis.com/v1beta"
        );
        let is_legacy_for_binding = match selected_vendor {
            Some(GatewayVendor::OpenaiCodex) => is_openai_legacy_url,
            Some(GatewayVendor::Gemini) => is_openai_legacy_url || is_gemini_legacy_url,
            Some(_) => false,
            // Which legacy URL is stale depends on the vendor, so leave it to
            // `normalize_endpoint_for`; clearing it here would drop a valid Anthropic or Copilot
            // override.
            None => false,
        };
        if is_other_vendor_default || is_legacy_for_binding {
            self.base_url = None;
        }
    }

    /// Resolves an already-normalized endpoint for the selected Gateway vendor.
    pub(crate) fn endpoint_for(&self, vendor: GatewayVendor) -> &str {
        self.base_url
            .as_ref()
            .map(|url| url.as_str().trim_end_matches('/'))
            .unwrap_or_else(|| vendor.default_base_url())
    }

    pub fn default_timeout_profile(&self) -> TimeoutProfile {
        if matches!(
            &self.gateway_binding,
            GatewayBinding::Pool(GatewayVendor::Muse)
        ) || self.model.trim().to_ascii_lowercase().starts_with("muse")
        {
            TimeoutProfile::Agentic
        } else {
            TimeoutProfile::Standard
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

    pub fn effective_account_concurrency(&self) -> usize {
        self.account_concurrency.unwrap_or(2).clamp(1, 8)
    }
}

pub(crate) fn validate_config(
    value: &Value,
) -> Result<String, crate::database::provider_config::ProviderConfigError> {
    let mut config: LlmGatewayConfig = serde_json::from_value(value.clone())
        .map_err(|_| crate::database::provider_config::ProviderConfigError::Invalid)?;
    config.normalize_endpoint();
    if !config.valid() {
        return Err(crate::database::provider_config::ProviderConfigError::Invalid);
    }
    serde_json::to_string(&config)
        .map_err(|_| crate::database::provider_config::ProviderConfigError::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_browser_fields_are_read_but_omitted_when_written() {
        let legacy = serde_json::json!({
            "gateway_binding": "pool:muse",
            "model": "muse-chat",
            "cdp_port": 1,
            "headless": false,
        });

        let written = validate_config(&legacy).expect("legacy config should remain valid");
        let written: serde_json::Value = serde_json::from_str(&written).unwrap();

        assert!(written.get("cdp_port").is_none());
        assert!(written.get("headless").is_none());
    }

    #[test]
    fn profile_resolve_legacy_60s_does_not_cap_standard_or_agentic() {
        let raw =
            r#"{"gateway_binding":"pool:openai_codex","model":"gpt-5.3-codex","timeout_ms":60000}"#;
        let cfg: LlmGatewayConfig = serde_json::from_str(raw).expect("parse legacy config");
        assert!(cfg.valid());
        let limits = cfg.resolved_limits();
        assert_eq!(limits.first_byte, Duration::from_secs(120));
        assert_eq!(limits.idle, Duration::from_secs(90));
        assert_eq!(limits.max_total, Duration::from_secs(600));

        let muse_raw = r#"{"gateway_binding":"pool:muse","model":"muse-chat","timeout_ms":60000}"#;
        let muse_cfg: LlmGatewayConfig = serde_json::from_str(muse_raw).expect("parse muse");
        assert!(muse_cfg.valid());
        let muse_limits = muse_cfg.resolved_limits();
        assert_eq!(muse_limits.first_byte, Duration::from_secs(180));
        assert_eq!(muse_limits.idle, Duration::from_secs(180));
        assert_eq!(muse_limits.max_total, Duration::from_secs(1800));
    }

    #[test]
    fn normalize_endpoint_covers_all_legacy_resolution_branches() {
        let cases = [
            // The old OpenAI endpoint was a legacy Codex URL.
            (
                GatewayVendor::OpenaiCodex,
                "https://api.openai.com/v1",
                true,
            ),
            (GatewayVendor::OpenaiCodex, "https://api.openai.com", true),
            // Both Gemini legacy bases and both old OpenAI URLs were corrected for Gemini.
            (
                GatewayVendor::Gemini,
                "https://generativelanguage.googleapis.com/v1beta/openai",
                true,
            ),
            (
                GatewayVendor::Gemini,
                "https://generativelanguage.googleapis.com/v1beta",
                true,
            ),
            (GatewayVendor::Gemini, "https://api.openai.com/v1", true),
            (GatewayVendor::Gemini, "https://api.openai.com", true),
            // A default belonging to a different vendor is discarded.
            (
                GatewayVendor::OpenaiCodex,
                "https://api.anthropic.com/v1",
                true,
            ),
            // A default belonging to the selected vendor remains a valid explicit override.
            (
                GatewayVendor::OpenaiCodex,
                "https://chatgpt.com/backend-api/codex",
                false,
            ),
            // Every other vendor default is covered by the same rule.
            (
                GatewayVendor::Anthropic,
                "https://chatgpt.com/backend-api/codex",
                true,
            ),
            (
                GatewayVendor::Anthropic,
                "https://daily-cloudcode-pa.googleapis.com/v1internal",
                true,
            ),
            (
                GatewayVendor::Anthropic,
                "https://api.githubcopilot.com",
                true,
            ),
            (GatewayVendor::Anthropic, "https://muse.ai", true),
            // A genuine override is retained exactly for the wire layer.
            (
                GatewayVendor::OpenaiCodex,
                "https://gateway.example.test/custom/v2/",
                false,
            ),
        ];

        for (vendor, raw, expected_none) in cases {
            let mut config = config_with_base_url(vendor, raw);
            config.normalize_endpoint();
            assert_eq!(
                config.base_url.is_none(),
                expected_none,
                "normalization for {raw}"
            );
            if !expected_none {
                assert_eq!(config.base_url.unwrap().as_str(), raw);
            }
        }
    }

    #[test]
    fn account_binding_clears_legacy_urls_only_for_the_bound_vendor() {
        let mut config =
            config_with_base_url(GatewayVendor::Anthropic, "https://api.openai.com/v1");
        config.gateway_binding = GatewayBinding::Account("acct".to_owned());

        config.normalize_endpoint();
        assert!(
            config.base_url.is_some(),
            "load time cannot know the vendor"
        );

        let mut anthropic = config.clone();
        anthropic.normalize_endpoint_for(GatewayVendor::Anthropic);
        assert!(anthropic.base_url.is_some());

        let mut codex = config;
        codex.normalize_endpoint_for(GatewayVendor::OpenaiCodex);
        assert!(codex.base_url.is_none());
    }

    fn config_with_base_url(vendor: GatewayVendor, raw: &str) -> LlmGatewayConfig {
        LlmGatewayConfig {
            gateway_binding: GatewayBinding::Pool(vendor),
            model: "test-model".to_owned(),
            base_url: Some(Url::parse(raw).expect("test endpoint")),
            timeout_ms: 60_000,
            timeout_profile: None,
            first_byte_ms: None,
            idle_ms: None,
            max_total_ms: None,
            max_tokens: None,
            context_limit_tokens: None,
            reasoning_effort: None,
            temperature_percent: None,
            tags: None,
            account_concurrency: None,
            cdp_port: None,
            headless: None,
        }
    }

    #[test]
    fn profile_resolve_legacy_larger_than_default_raises_max_total() {
        let limits = resolve(
            Some(TimeoutProfile::Standard),
            CustomLimits::default(),
            900_000,
        );
        assert_eq!(limits.first_byte, Duration::from_secs(120));
        assert_eq!(limits.idle, Duration::from_secs(90));
        assert_eq!(limits.max_total, Duration::from_secs(900));
    }

    #[test]
    fn profile_resolve_custom_and_validation() {
        let custom = CustomLimits {
            first_byte_ms: Some(45_000),
            idle_ms: Some(30_000),
            max_total_ms: Some(300_000),
        };
        assert!(valid_timeout_bounds(
            Some(TimeoutProfile::Custom),
            custom,
            60_000
        ));
        let limits = resolve(Some(TimeoutProfile::Custom), custom, 60_000);
        assert_eq!(limits.first_byte, Duration::from_secs(45));
        assert_eq!(limits.idle, Duration::from_secs(30));
        assert_eq!(limits.max_total, Duration::from_secs(300));

        // idle > max_total is rejected
        assert!(!valid_timeout_bounds(
            Some(TimeoutProfile::Custom),
            CustomLimits {
                first_byte_ms: Some(30_000),
                idle_ms: Some(120_000),
                max_total_ms: Some(60_000),
            },
            60_000,
        ));
    }
}
