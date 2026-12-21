//! The `Gateway` value: its leases, catalog and HTTP client, and the refusals it returns before
//! any account is leased.

use std::{sync::Arc, time::Duration};

use llm_types::{LlmError, LlmEventStream};

use crate::{
    GatewayBinding, GatewayCallError, GatewayCallErrorKind, GatewayLeases, GatewayModels,
    GatewayVendor,
    wire::{CallDetailSink, new_call_detail_sink, take_call_detail},
};

/// HTTP entry point for gateway calls. Build one per provider, so its client carries that
/// provider's read timeout.
pub struct Gateway {
    pub(super) leases: Arc<GatewayLeases>,
    pub(super) models: GatewayModels,
    pub(super) http: reqwest::Client,
    /// Endpoint every call on this facade uses instead of the vendor default. `None` in
    /// production: catalog rows carry no base URL.
    pub(super) endpoint: Option<url::Url>,
}

/// An open chat stream and the account that serves it.
pub struct GatewayCallStream {
    pub events: LlmEventStream,
    pub account_key: Option<String>,
    pub(super) detail: CallDetailSink,
}

impl GatewayCallStream {
    /// A stream that did not go through a gateway call, so it has no failure detail to report.
    pub fn direct(events: LlmEventStream) -> Self {
        Self {
            events,
            account_key: None,
            detail: new_call_detail_sink(),
        }
    }

    /// Takes the upstream's own text for the failure that ended this stream, if it has one. Only
    /// the log may carry it: it can quote an upstream body.
    pub fn failure_detail(&self) -> Option<String> {
        take_call_detail(&self.detail)
    }
}

impl std::fmt::Debug for GatewayCallStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GatewayCallStream")
            .field("account_key", &self.account_key)
            .finish_non_exhaustive()
    }
}

/// HTTP client for gateway calls: 15 s to connect, and `read_timeout` between reads.
pub(crate) fn http_client(read_timeout: Duration) -> Result<reqwest::Client, LlmError> {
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
    pub(crate) fn ensure_bound_vendor(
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
pub(super) fn refused_before_lease() -> GatewayCallError {
    GatewayCallError {
        kind: GatewayCallErrorKind::Attempt(crate::FailureKind::Rejected),
        account_key: None,
        detail: None,
    }
}

/// Refusal of a model the catalog does not serve (G5). Typed apart from `refused_before_lease`,
/// so callers can tell it from a vendor mismatch.
pub(super) fn refused_model() -> GatewayCallError {
    GatewayCallError {
        kind: GatewayCallErrorKind::Refused,
        account_key: None,
        detail: None,
    }
}
