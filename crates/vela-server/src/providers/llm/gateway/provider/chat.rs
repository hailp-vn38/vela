use std::sync::Arc;

use crate::{
    providers::llm::{LlmError, LlmEventStream, LlmRequest},
    services::llm_gateway::{
        AttemptFailure, FailureKind, GatewayCallError, GatewayCallErrorKind, GatewayLease,
        GatewayVendor,
    },
};

use super::super::{
    config::LlmGatewayConfig, wire_anthropic, wire_codex, wire_gemini, wire_openai,
};
use super::{
    CallDetailSink, GatewayCallStream, LlmGatewayProvider, WireError, log_gateway_call_error,
    new_call_detail_sink, take_call_detail,
};

impl LlmGatewayProvider {
    async fn dispatch_chat_wire(
        &self,
        endpoint: &str,
        lease: &GatewayLease,
        effective_cfg: &LlmGatewayConfig,
        request: &LlmRequest,
        detail_sink: &CallDetailSink,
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
                    Arc::clone(detail_sink),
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
                    detail_sink,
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

    pub(crate) async fn open_chat_stream_call(
        &self,
        effective_cfg: &LlmGatewayConfig,
        request: &LlmRequest,
    ) -> Result<GatewayCallStream, GatewayCallError> {
        if self.hub.vendor_of(&effective_cfg.gateway_binding) == Some(GatewayVendor::Muse) {
            let detail_sink = new_call_detail_sink();
            let events = self.spawn_muse_chat_stream(effective_cfg, request);
            return Ok(GatewayCallStream {
                events,
                account_key: None,
                detail_sink,
            });
        }

        self.hub
            .run(&effective_cfg.gateway_binding, |lease| {
                let endpoint = Self::resolve_endpoint_for(effective_cfg, &lease).to_owned();
                let detail_sink = new_call_detail_sink();
                async move {
                    self.dispatch_chat_wire(&endpoint, &lease, effective_cfg, request, &detail_sink)
                        .await
                        .map(|stream| (stream, detail_sink.clone()))
                        .map_err(|error| {
                            let detail = take_call_detail(&detail_sink);
                            AttemptFailure {
                                kind: match error {
                                    WireError::RateLimited { retry_after_secs } => {
                                        FailureKind::RateLimited { retry_after_secs }
                                    }
                                    WireError::Unauthorized => FailureKind::Unauthorized,
                                    WireError::HttpUnavailable => FailureKind::Transient,
                                    WireError::HttpRejected => FailureKind::Rejected,
                                    WireError::Other => FailureKind::Fatal,
                                },
                                committed: false,
                                detail,
                            }
                        })
                }
            })
            .await
            .map(|outcome| GatewayCallStream {
                events: outcome.value.0,
                account_key: Some(outcome.account_key),
                detail_sink: outcome.value.1,
            })
            .map_err(|mut error| {
                if let GatewayCallErrorKind::NoLease(kind) = error.kind {
                    let detail = format!(
                        "no active OAuth account lease available for gateway binding '{}' ({kind:?})",
                        effective_cfg.gateway_binding.as_config_string()
                    );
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
            .map(|stream| stream.events)
            .map_err(|error| {
                log_gateway_call_error(&error);
                GatewayCallError::into_llm_error(error)
            })
    }
}
