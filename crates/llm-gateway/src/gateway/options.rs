use url::Url;

use crate::{GatewayModel, GatewayVendor};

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
    pub(crate) fn from_model(row: &GatewayModel) -> Self {
        Self {
            bound_vendor: row.settings.model_ref.vendor(),
            model: row.settings.model_ref.model().to_owned(),
            base_url: None,
            max_tokens: row.settings.max_tokens,
            temperature_percent: row.settings.temperature_percent,
            reasoning_effort: row.settings.reasoning_effort.clone(),
            strict_completion: false,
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
