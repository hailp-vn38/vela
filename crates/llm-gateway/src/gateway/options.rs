use llm_types::{GenerationOverrides, effective_generation};
use url::Url;

use crate::{GatewayModel, GatewayVendor};

/// What a caller asks of one call on top of the model's catalog row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CallMode {
    /// A stream that ends before its completion event is a failure (the agent route).
    pub strict_completion: bool,
    /// Use `medium` reasoning when neither the row nor the request names an effort.
    pub force_reasoning: bool,
}

/// Parameters for one upstream call on a model, resolved by the caller: the model's configured
/// values after any per-request overrides have been applied.
#[derive(Clone, Debug)]
pub struct CallOptions {
    /// Vendor the caller was bound to when it was built. A lease from any other vendor is refused.
    pub bound_vendor: GatewayVendor,
    pub model: String,
    /// Endpoint override. `None` uses the vendor's default base URL.
    pub base_url: Option<Url>,
    pub max_tokens: Option<u32>,
    pub temperature_percent: Option<u16>,
    pub reasoning_effort: Option<String>,
    pub strict_completion: bool,
}

impl CallOptions {
    /// Options for a call on a catalog row. The row's vendor is the one the call is bound to.
    /// The request's overrides are merged over the row by `effective_generation`.
    pub(crate) fn from_model(
        row: &GatewayModel,
        overrides: Option<&GenerationOverrides>,
        mode: CallMode,
    ) -> Self {
        let pool = GenerationOverrides {
            max_tokens: row.settings.max_tokens,
            temperature_percent: row.settings.temperature_percent,
            reasoning_effort: row.settings.reasoning_effort.clone(),
        };
        let merged = effective_generation(pool, row.settings.context_limit_tokens, overrides);
        let reasoning_effort = merged
            .reasoning_effort
            .or_else(|| mode.force_reasoning.then(|| "medium".to_owned()));
        Self {
            bound_vendor: row.settings.model_ref.vendor(),
            model: row.settings.model_ref.model().to_owned(),
            base_url: None,
            max_tokens: merged.max_tokens,
            temperature_percent: merged.temperature_percent,
            reasoning_effort,
            strict_completion: mode.strict_completion,
        }
    }

    /// Endpoint for a lease of `vendor`, without a trailing slash.
    pub(crate) fn endpoint_for(&self, vendor: GatewayVendor) -> &str {
        self.base_url
            .as_ref()
            .map(|url| url.as_str().trim_end_matches('/'))
            .unwrap_or_else(|| vendor.default_base_url())
    }
}
