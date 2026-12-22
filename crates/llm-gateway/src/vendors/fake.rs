//! Deterministic in-memory vendor driver for the hub tests.

use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering},
};

use async_trait::async_trait;

use super::{
    DeviceCodeGrant, DevicePollOutcome, ExchangedOAuthAccount, GatewayUpstreamModel,
    OAuthVendorDriver, gemini,
};
use crate::types::{
    GatewayError, GatewayQuotaWindow, GatewayVendor, OAuthTokenBundle, VendorQuotaSnapshot,
};

/// Deterministic in-memory fake driver used in `LlmGatewayHub` integration tests.
pub struct FakeOAuthVendorDriver {
    vendor: GatewayVendor,
    refresh_calls: AtomicUsize,
    quota_calls: AtomicUsize,
    device_poll_calls: AtomicUsize,
    device_ready: Mutex<bool>,
    next_device_poll_interval: Mutex<Option<u64>>,
    next_email: Mutex<Option<String>>,
    next_expires_at: Mutex<Option<i64>>,
    next_quota: Mutex<Option<VendorQuotaSnapshot>>,
    next_refresh_error: Mutex<Option<GatewayError>>,
    models_rejected_token: Mutex<Option<String>>,
}

impl FakeOAuthVendorDriver {
    pub fn new(vendor: GatewayVendor) -> Self {
        Self {
            vendor,
            refresh_calls: AtomicUsize::new(0),
            quota_calls: AtomicUsize::new(0),
            device_poll_calls: AtomicUsize::new(0),
            device_ready: Mutex::new(false),
            next_device_poll_interval: Mutex::new(Some(0)),
            next_email: Mutex::new(Some(format!("{}@example.com", vendor.as_str()))),
            next_expires_at: Mutex::new(Some(4_102_444_800)), // 2100-01-01
            next_quota: Mutex::new(None),
            next_refresh_error: Mutex::new(None),
            models_rejected_token: Mutex::new(None),
        }
    }

    /// Makes every `refresh_token` call fail with `err` until cleared with `None`.
    pub fn set_next_refresh_error(&self, err: Option<GatewayError>) {
        *self
            .next_refresh_error
            .lock()
            .expect("next_refresh_error mutex") = err;
    }

    /// Makes `list_models` answer 401 to this access token.
    pub fn set_models_rejected_token(&self, token: &str) {
        *self
            .models_rejected_token
            .lock()
            .expect("models_rejected_token mutex") = Some(token.to_owned());
    }

    pub fn set_device_ready(&self, ready: bool) {
        *self.device_ready.lock().expect("device_ready mutex") = ready;
    }

    pub fn set_next_device_poll_interval(&self, interval: Option<u64>) {
        *self
            .next_device_poll_interval
            .lock()
            .expect("next_device_poll_interval mutex") = interval;
    }

    pub fn device_poll_call_count(&self) -> usize {
        self.device_poll_calls.load(Ordering::SeqCst)
    }

    pub fn set_next_expires_at(&self, expires_at: Option<i64>) {
        *self.next_expires_at.lock().expect("next_expires_at mutex") = expires_at;
    }

    pub fn set_next_quota(&self, quota: Option<VendorQuotaSnapshot>) {
        *self.next_quota.lock().expect("next_quota mutex") = quota;
    }

    pub fn refresh_call_count(&self) -> usize {
        self.refresh_calls.load(Ordering::SeqCst)
    }

    pub fn quota_call_count(&self) -> usize {
        self.quota_calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl OAuthVendorDriver for FakeOAuthVendorDriver {
    fn vendor(&self) -> GatewayVendor {
        self.vendor
    }

    fn build_pkce_authorize_url(
        &self,
        state: &str,
        code_challenge: &str,
        redirect_uri: &str,
    ) -> Result<String, GatewayError> {
        let mut url = url::Url::parse(&format!(
            "https://auth.{}.test/oauth/authorize",
            self.vendor.as_str()
        ))
        .map_err(|_| GatewayError::OAuthCallbackInvalid)?;
        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("state", state)
            .append_pair("code_challenge", code_challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("redirect_uri", redirect_uri);
        Ok(url.to_string())
    }

    async fn exchange_pkce_code(
        &self,
        code: &str,
        _state: &str,
        code_verifier: &str,
        _redirect_uri: &str,
    ) -> Result<ExchangedOAuthAccount, GatewayError> {
        if code == "invalid_code" || code_verifier.is_empty() {
            return Err(GatewayError::OAuthExchangeFailed(
                "invalid_grant".to_owned(),
            ));
        }
        let email = self.next_email.lock().expect("next_email").clone();
        let expires_at = *self.next_expires_at.lock().expect("next_expires_at");
        Ok(ExchangedOAuthAccount {
            bundle: OAuthTokenBundle {
                access_token: format!("tok_{}_{}", self.vendor.as_str(), code),
                refresh_token: Some(format!("ref_{}_{}", self.vendor.as_str(), code)),
                upstream_oauth_token: None,
                account_context_id: match self.vendor {
                    GatewayVendor::OpenaiCodex => Some("acct_codex_test".to_owned()),
                    GatewayVendor::Gemini => Some("proj_gemini_test".to_owned()),
                    _ => None,
                },
            },
            account_email: email,
            expires_at,
        })
    }

    async fn start_device_flow(&self) -> Result<DeviceCodeGrant, GatewayError> {
        Ok(DeviceCodeGrant {
            device_code: "dev_code_copilot_123".to_owned(),
            user_code: "ABCD-1234".to_owned(),
            verification_uri: "https://github.com/login/device".to_owned(),
            interval_secs: 5,
            expires_in_secs: 900,
        })
    }

    async fn poll_device_flow(&self, device_code: &str) -> Result<DevicePollOutcome, GatewayError> {
        self.device_poll_calls.fetch_add(1, Ordering::SeqCst);
        if device_code != "dev_code_copilot_123" {
            return Ok(DevicePollOutcome::Failed("bad_device_code".to_owned()));
        }
        let ready = *self.device_ready.lock().expect("device_ready");
        if !ready {
            let next_interval_secs = *self
                .next_device_poll_interval
                .lock()
                .expect("next_device_poll_interval");
            return Ok(DevicePollOutcome::Pending { next_interval_secs });
        }
        let expires_at = *self.next_expires_at.lock().expect("next_expires_at");
        Ok(DevicePollOutcome::Completed(ExchangedOAuthAccount {
            bundle: OAuthTokenBundle {
                access_token: "tid_copilot_bearer_token_01".to_owned(),
                refresh_token: None,
                upstream_oauth_token: Some("ghu_github_oauth_token_01".to_owned()),
                account_context_id: None,
            },
            account_email: Some("copilot@github.test".to_owned()),
            expires_at,
        }))
    }

    async fn refresh_token(
        &self,
        current: &OAuthTokenBundle,
    ) -> Result<ExchangedOAuthAccount, GatewayError> {
        let seq = self.refresh_calls.fetch_add(1, Ordering::SeqCst) + 1;
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        if let Some(err) = self
            .next_refresh_error
            .lock()
            .expect("next_refresh_error mutex")
            .clone()
        {
            return Err(err);
        }
        let access_token = format!("tok_refreshed_{}_{seq}", self.vendor.as_str());
        Ok(ExchangedOAuthAccount {
            bundle: OAuthTokenBundle {
                access_token,
                refresh_token: current
                    .refresh_token
                    .clone()
                    .or_else(|| Some(format!("ref_{}_{seq}", self.vendor.as_str()))),
                upstream_oauth_token: current.upstream_oauth_token.clone(),
                account_context_id: current.account_context_id.clone(),
            },
            account_email: None,
            expires_at: Some(4_102_444_800),
        })
    }

    async fn fetch_quota(
        &self,
        _bundle: &OAuthTokenBundle,
    ) -> Result<VendorQuotaSnapshot, GatewayError> {
        self.quota_calls.fetch_add(1, Ordering::SeqCst);
        if let Some(custom) = self.next_quota.lock().expect("next_quota").clone() {
            return Ok(custom);
        }
        let now = crate::clock::unix_seconds().unwrap_or(1_760_000_000);
        Ok(VendorQuotaSnapshot {
            plan: Some(format!("{} Pro", self.vendor.display_name())),
            limit_reached: false,
            windows: vec![
                GatewayQuotaWindow {
                    name: "5h".to_owned(),
                    used: 20.0,
                    total: 100.0,
                    remaining_percentage: 80.0,
                    reset_at: Some(now + 14_400),
                    unlimited: false,
                    unit: Some("%".to_owned()),
                },
                GatewayQuotaWindow {
                    name: "Weekly".to_owned(),
                    used: 35.0,
                    total: 100.0,
                    remaining_percentage: 65.0,
                    reset_at: Some(now + 432_000),
                    unlimited: false,
                    unit: Some("%".to_owned()),
                },
            ],
            message: None,
            discovered_account_context_id: None,
        })
    }

    async fn list_models(
        &self,
        bundle: &OAuthTokenBundle,
    ) -> Result<Vec<GatewayUpstreamModel>, GatewayError> {
        let rejected = self
            .models_rejected_token
            .lock()
            .expect("models_rejected_token mutex")
            .clone();
        if rejected.as_deref() == Some(bundle.access_token.as_str()) {
            return Err(GatewayError::AccountReauthRequired);
        }
        Ok(vec![GatewayUpstreamModel {
            model: format!("{}-upstream", self.vendor.as_str()),
            display_name: format!("{} Upstream", self.vendor.display_name()),
            context_limit_tokens: Some(200_000),
            max_tokens: None,
        }])
    }

    fn extra_headers_for(&self, bundle: &OAuthTokenBundle) -> Vec<(String, String)> {
        match self.vendor {
            GatewayVendor::Anthropic => vec![
                ("anthropic-version".to_owned(), "2023-06-01".to_owned()),
                ("anthropic-beta".to_owned(), "oauth-2025-04-20".to_owned()),
            ],
            GatewayVendor::OpenaiCodex => bundle
                .account_context_id
                .as_ref()
                .map(|id| vec![("ChatGPT-Account-Id".to_owned(), id.clone())])
                .unwrap_or_default(),
            GatewayVendor::Gemini => vec![(
                "User-Agent".to_owned(),
                gemini::ANTIGRAVITY_USER_AGENT.to_owned(),
            )],
            GatewayVendor::GithubCopilot => vec![
                ("Editor-Version".to_owned(), "vscode/1.96.0".to_owned()),
                (
                    "Copilot-Integration-Id".to_owned(),
                    "vscode-chat".to_owned(),
                ),
            ],
        }
    }
}
