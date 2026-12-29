pub mod anthropic;
pub mod gemini;
pub mod github_copilot;
mod models;
pub mod openai_codex;

pub use models::GatewayUpstreamModel;

#[cfg(any(test, feature = "test-support"))]
mod fake;
#[cfg(any(test, feature = "test-support"))]
pub use fake::FakeOAuthVendorDriver;

use std::{collections::BTreeMap, sync::Arc};

use async_trait::async_trait;
use serde_json::Value;

use super::types::{GatewayError, GatewayVendor, OAuthTokenBundle, VendorQuotaSnapshot};

pub(crate) fn parse_reset_timestamp(val: Option<&Value>) -> Option<i64> {
    let val = val?;
    if let Some(num) = val.as_i64() {
        if num <= 0 {
            return None;
        }
        return Some(if num >= 1_000_000_000_000 {
            num / 1000
        } else {
            num
        });
    }
    if let Some(num) = val.as_f64()
        && num.is_finite()
        && num > 0.0
    {
        let i = num as i64;
        return Some(if i >= 1_000_000_000_000 { i / 1000 } else { i });
    }
    let raw = val.as_str()?.trim();
    if raw.is_empty() {
        return None;
    }
    if let Ok(num) = raw.parse::<i64>()
        && num > 0
    {
        return Some(if num >= 1_000_000_000_000 {
            num / 1000
        } else {
            num
        });
    }
    if let Ok(dt) = raw.parse::<jiff::Timestamp>() {
        return Some(dt.as_second());
    }
    if let Ok(date) = jiff::civil::Date::strptime("%Y-%m-%d", raw)
        && let Ok(dt) = date.to_zoned_datetime(jiff::tz::TimeZone::UTC)
    {
        return Some(dt.timestamp().as_second());
    }
    None
}

#[derive(Debug, Clone)]
pub struct ExchangedOAuthAccount {
    pub bundle: OAuthTokenBundle,
    pub account_email: Option<String>,
    pub expires_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct DeviceCodeGrant {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub interval_secs: u64,
    pub expires_in_secs: u64,
}

#[derive(Debug, Clone)]
pub enum DevicePollOutcome {
    Pending { next_interval_secs: Option<u64> },
    Completed(ExchangedOAuthAccount),
    Failed(String),
}

/// Internal Seam encapsulating the 4 external OAuth 2.0 providers.
#[async_trait]
pub trait OAuthVendorDriver: Send + Sync {
    fn vendor(&self) -> GatewayVendor;

    fn default_redirect_uri(&self) -> &'static str {
        "http://localhost:54545/callback"
    }

    fn requires_fixed_redirect_uri(&self) -> bool {
        false
    }

    fn resolve_redirect_uri(&self, requested: Option<&str>) -> String {
        if self.requires_fixed_redirect_uri() {
            return self.default_redirect_uri().to_owned();
        }
        requested
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.default_redirect_uri())
            .to_owned()
    }

    fn build_pkce_authorize_url(
        &self,
        _state: &str,
        _code_challenge: &str,
        _redirect_uri: &str,
    ) -> Result<String, GatewayError> {
        Err(GatewayError::OAuthExchangeFailed(
            "pkce_not_supported_for_vendor".to_owned(),
        ))
    }

    async fn exchange_pkce_code(
        &self,
        _code: &str,
        _state: &str,
        _code_verifier: &str,
        _redirect_uri: &str,
    ) -> Result<ExchangedOAuthAccount, GatewayError> {
        Err(GatewayError::OAuthExchangeFailed(
            "pkce_not_supported_for_vendor".to_owned(),
        ))
    }

    async fn start_device_flow(&self) -> Result<DeviceCodeGrant, GatewayError> {
        Err(GatewayError::OAuthExchangeFailed(
            "device_flow_not_supported_for_vendor".to_owned(),
        ))
    }

    async fn poll_device_flow(
        &self,
        _device_code: &str,
    ) -> Result<DevicePollOutcome, GatewayError> {
        Err(GatewayError::OAuthExchangeFailed(
            "device_flow_not_supported_for_vendor".to_owned(),
        ))
    }

    async fn refresh_token(
        &self,
        current: &OAuthTokenBundle,
    ) -> Result<ExchangedOAuthAccount, GatewayError>;

    async fn fetch_quota(
        &self,
        bundle: &OAuthTokenBundle,
    ) -> Result<VendorQuotaSnapshot, GatewayError>;

    /// The models the vendor itself lists for this account.
    async fn list_models(
        &self,
        bundle: &OAuthTokenBundle,
    ) -> Result<Vec<GatewayUpstreamModel>, GatewayError> {
        let vendor = self.vendor();
        models::fetch(
            vendor,
            vendor.default_base_url(),
            bundle,
            self.extra_headers_for(bundle),
        )
        .await
    }

    fn extra_headers_for(&self, bundle: &OAuthTokenBundle) -> Vec<(String, String)>;

    fn proactive_refresh_margin_secs(&self, default_margin_secs: i64) -> i64 {
        default_margin_secs
    }

    /// Whether the watchdog may retry an account parked in `reauth_required`.  By default only
    /// one parked by a transient failure (`oauth_exchange_failed`) that still holds a credential
    /// to refresh with; an upstream that rejected the grant needs a real login.
    fn can_self_heal_reauth(&self, bundle: &OAuthTokenBundle, last_error: Option<&str>) -> bool {
        last_error == Some(GatewayError::OAuthExchangeFailed(String::new()).code())
            && (bundle
                .refresh_token
                .as_deref()
                .is_some_and(|t| !t.is_empty())
                || bundle
                    .upstream_oauth_token
                    .as_deref()
                    .is_some_and(|t| !t.is_empty()))
    }

    /// Transient failures (network, timeout, 429, 5xx) only cool the account down; anything else
    /// persists `reauth_required`.
    fn is_transient_refresh_error(&self, err: &GatewayError) -> bool {
        matches!(err, GatewayError::OAuthExchangeFailed(_))
    }
}

/// Classifies a non-2xx token-refresh response: the upstream rejecting the grant itself
/// (400/401/403) needs a new login, every other status is worth retrying later.
pub(crate) fn refresh_failure_for_status(status: u16) -> GatewayError {
    match status {
        400 | 401 | 403 => GatewayError::AccountReauthRequired,
        other => GatewayError::OAuthExchangeFailed(format!("refresh_http_{other}")),
    }
}

pub fn default_vendor_drivers() -> BTreeMap<GatewayVendor, Arc<dyn OAuthVendorDriver>> {
    let mut map: BTreeMap<GatewayVendor, Arc<dyn OAuthVendorDriver>> = BTreeMap::new();
    map.insert(
        GatewayVendor::Anthropic,
        Arc::new(anthropic::AnthropicOAuthDriver::new()),
    );
    map.insert(
        GatewayVendor::OpenaiCodex,
        Arc::new(openai_codex::OpenAiCodexOAuthDriver::new()),
    );
    map.insert(
        GatewayVendor::Gemini,
        Arc::new(gemini::GeminiOAuthDriver::new()),
    );
    map.insert(
        GatewayVendor::GithubCopilot,
        Arc::new(github_copilot::GithubCopilotOAuthDriver::new()),
    );
    map
}

#[cfg(test)]
#[path = "models_tests.rs"]
mod models_tests;
