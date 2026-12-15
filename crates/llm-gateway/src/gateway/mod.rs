//! Facade for LLM calls on a gateway binding. A provider builds one `Gateway` and calls
//! `open_chat` or `vision` on it; account selection, failover and the wire stay behind it.

mod call;
mod chat;
mod options;
mod vision;

use std::{sync::Arc, time::Duration};

use llm_types::{LlmError, LlmEventStream};

use crate::{
    GatewayBinding, GatewayCallError, GatewayCallErrorKind, GatewayLeases, GatewayModels,
    GatewayVendor, wire::CallDetailSink,
};

pub use options::{CallMode, CallOptions};

/// HTTP entry point for gateway calls. Build one per provider, so its client carries that
/// provider's read timeout.
pub struct Gateway {
    leases: Arc<GatewayLeases>,
    models: GatewayModels,
    http: reqwest::Client,
    /// Endpoint every call on this facade uses instead of the vendor default. `None` in
    /// production: catalog rows carry no base URL.
    endpoint: Option<url::Url>,
}

/// An open chat stream and the account that serves it.
pub struct GatewayCallStream {
    pub events: LlmEventStream,
    pub account_key: Option<String>,
    pub detail_sink: CallDetailSink,
}

impl std::fmt::Debug for GatewayCallStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GatewayCallStream")
            .field("account_key", &self.account_key)
            .finish_non_exhaustive()
    }
}

/// HTTP client for gateway calls: 15 s to connect, and `read_timeout` between reads.
pub fn http_client(read_timeout: Duration) -> Result<reqwest::Client, LlmError> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(read_timeout)
        .build()
        .map_err(|_| LlmError::Failed)
}

impl Gateway {
    pub fn new(leases: Arc<GatewayLeases>, read_timeout: Duration) -> Result<Self, LlmError> {
        let models = GatewayModels::new(leases.pool.clone());
        Ok(Self {
            leases,
            models,
            http: http_client(read_timeout)?,
            endpoint: None,
        })
    }

    /// Sends every call on this facade to `endpoint` instead of the vendor's default URL.
    pub fn with_endpoint(mut self, endpoint: Option<url::Url>) -> Self {
        self.endpoint = endpoint;
        self
    }

    /// Refuses a call when `binding` no longer resolves to the vendor the caller was bound to.
    pub fn ensure_bound_vendor(
        &self,
        binding: &GatewayBinding,
        bound_vendor: GatewayVendor,
    ) -> Result<(), LlmError> {
        let current = self.leases.vendor_of(binding);
        if current == Some(bound_vendor) {
            return Ok(());
        }
        if let GatewayBinding::Account(account_key) = binding {
            tracing::warn!(
                event = "llm_gateway_vendor_binding_changed",
                account_key,
                bound_vendor = ?bound_vendor,
                current_vendor = ?current,
                "Gateway provider remains bound to its original account vendor"
            );
        }
        Err(LlmError::Rejected)
    }
}

/// Refusal returned before any account is leased, so no account is named in it.
fn refused_before_lease() -> GatewayCallError {
    GatewayCallError {
        kind: GatewayCallErrorKind::Attempt(crate::FailureKind::Rejected),
        account_key: None,
        detail: None,
    }
}

/// Refusal of a model the catalog does not serve (G5). Typed apart from `refused_before_lease`,
/// so callers can tell it from a vendor mismatch.
fn refused_model() -> GatewayCallError {
    GatewayCallError {
        kind: GatewayCallErrorKind::Refused,
        account_key: None,
        detail: None,
    }
}
