use std::sync::Arc;

use crate::{
    providers::llm::{LlmError, LlmEventStream, LlmRequest},
    services::llm_gateway::{
        AttemptFailure, FailureKind, GatewayBinding, GatewayCallError, GatewayCallErrorKind,
        GatewayLease, GatewayVendor, NoLease,
    },
};

use super::super::{
    config::LlmGatewayConfig, wire_anthropic, wire_codex, wire_gemini, wire_openai,
};
use super::{LlmGatewayProvider, MAX_POOL_FAILOVER_ATTEMPTS, WireError, record_wire_detail};

impl LlmGatewayProvider {
    async fn dispatch_chat_wire(
        &self,
        endpoint: &str,
        lease: &GatewayLease,
        effective_cfg: &LlmGatewayConfig,
        request: &LlmRequest,
    ) -> Result<LlmEventStream, WireError> {
        match lease.vendor {
            GatewayVendor::Anthropic => {
                wire_anthropic::open_sse_stream(&self.http, endpoint, lease, effective_cfg, request)
                    .await
            }
            GatewayVendor::OpenaiCodex => {
                wire_codex::open_sse_stream_with_detail(
                    &self.http,
                    endpoint,
                    lease,
                    effective_cfg,
                    request,
                    Arc::clone(&self.last_error_detail),
                )
                .await
            }
            GatewayVendor::Gemini => {
                wire_gemini::open_sse_stream(
                    &self.http,
                    endpoint,
                    lease,
                    effective_cfg,
                    request,
                    &self.last_error_detail,
                )
                .await
            }
            GatewayVendor::GithubCopilot => {
                wire_openai::open_sse_stream(&self.http, endpoint, lease, effective_cfg, request)
                    .await
            }
            GatewayVendor::Muse => unreachable!("handled above"),
        }
    }

    pub(crate) async fn open_chat_stream_with_config(
        &self,
        effective_cfg: &LlmGatewayConfig,
        request: &LlmRequest,
    ) -> Result<LlmEventStream, WireError> {
        self.open_chat_stream_call(effective_cfg, request)
            .await
            .map_err(|error| match error.kind {
                GatewayCallErrorKind::NoLease(NoLease::CoolingDown) => {
                    WireError::NoLease(super::NoLeaseKind::CoolingDown)
                }
                GatewayCallErrorKind::NoLease(NoLease::NeedsReauth)
                | GatewayCallErrorKind::Attempt(FailureKind::Unauthorized) => {
                    WireError::NoLease(super::NoLeaseKind::NeedsReauth)
                }
                GatewayCallErrorKind::NoLease(NoLease::Unavailable)
                | GatewayCallErrorKind::Attempt(FailureKind::Rejected) => {
                    WireError::NoLease(super::NoLeaseKind::Unavailable)
                }
                GatewayCallErrorKind::Attempt(FailureKind::RateLimited { retry_after_secs }) => {
                    WireError::RateLimited { retry_after_secs }
                }
                GatewayCallErrorKind::Attempt(FailureKind::Transient) => WireError::HttpUnavailable,
                GatewayCallErrorKind::Attempt(FailureKind::Fatal) => WireError::Other,
            })
    }

    async fn open_chat_stream_call(
        &self,
        effective_cfg: &LlmGatewayConfig,
        request: &LlmRequest,
    ) -> Result<LlmEventStream, GatewayCallError> {
        self.clear_last_error_detail();
        if self.hub.vendor_of(&effective_cfg.gateway_binding) == Some(GatewayVendor::Muse) {
            let lease = self
                .hub
                .acquire_lease(&effective_cfg.gateway_binding)
                .map_err(|err| GatewayCallError {
                    kind: GatewayCallErrorKind::NoLease(match err {
                        crate::services::llm_gateway::GatewayError::AccountCoolingDown => {
                            NoLease::CoolingDown
                        }
                        crate::services::llm_gateway::GatewayError::AccountReauthRequired => {
                            NoLease::NeedsReauth
                        }
                        _ => NoLease::Unavailable,
                    }),
                    account_key: None,
                    detail: Some(format!(
                        "no active OAuth account lease available for gateway binding '{}' ({})",
                        effective_cfg.gateway_binding.as_config_string(),
                        err.code()
                    )),
                })?;
            let is_pool = matches!(effective_cfg.gateway_binding, GatewayBinding::Pool(_));
            let max_attempts = if is_pool {
                MAX_POOL_FAILOVER_ATTEMPTS
            } else {
                1
            };
            return Ok(self.spawn_muse_chat_stream(
                effective_cfg,
                request,
                lease,
                is_pool,
                max_attempts,
            ));
        }

        self.hub
            .run(&effective_cfg.gateway_binding, |lease| {
                let endpoint = Self::resolve_endpoint_for(effective_cfg, &lease).to_owned();
                async move {
                    self.dispatch_chat_wire(&endpoint, &lease, effective_cfg, request)
                        .await
                        .map_err(|error| AttemptFailure {
                            kind: match error {
                                WireError::RateLimited { retry_after_secs } => {
                                    FailureKind::RateLimited { retry_after_secs }
                                }
                                WireError::Unauthorized => FailureKind::Unauthorized,
                                WireError::HttpUnavailable => FailureKind::Transient,
                                WireError::HttpRejected => FailureKind::Rejected,
                                WireError::NoLease(_) | WireError::Other => FailureKind::Fatal,
                            },
                            committed: false,
                            detail: None,
                        })
                }
            })
            .await
            .map(|outcome| outcome.value)
            .map_err(|mut error| {
                if let GatewayCallErrorKind::NoLease(kind) = error.kind {
                    let detail = format!(
                        "no active OAuth account lease available for gateway binding '{}' ({kind:?})",
                        effective_cfg.gateway_binding.as_config_string()
                    );
                    record_wire_detail(&self.last_error_detail, detail.clone());
                    error.detail = Some(detail);
                }
                error
            })
    }

    pub(super) async fn open_chat_stream(
        &self,
        request: LlmRequest,
        force_reasoning: bool,
    ) -> Result<LlmEventStream, LlmError> {
        let mut effective_cfg = self.config.clone();
        if force_reasoning && effective_cfg.reasoning_effort.is_none() {
            effective_cfg.reasoning_effort = Some("medium".to_owned());
        }
        self.open_chat_stream_call(&effective_cfg, &request)
            .await
            .map_err(GatewayCallError::into_llm_error)
    }
}
