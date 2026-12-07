use crate::{
    providers::llm::{
        GenerationOverrides, LlmError, LlmEventStream, LlmRequest, effective_generation,
    },
    services::llm_gateway::{AttemptFailure, FailureKind, GatewayCallError, GatewayCallErrorKind},
};

use super::super::{config::LlmGatewayConfig, wire::WireCtx};
use super::{GatewayCallStream, GatewayHttpProvider, log_gateway_call_error, new_call_detail_sink};

impl GatewayHttpProvider {
    pub(crate) async fn open_chat_stream_call(
        &self,
        effective_cfg: &LlmGatewayConfig,
        request: &LlmRequest,
        strict_completion: bool,
    ) -> Result<GatewayCallStream, GatewayCallError> {
        self.ensure_bound_vendor().map_err(|_| GatewayCallError {
            kind: crate::services::llm_gateway::GatewayCallErrorKind::Attempt(
                FailureKind::Rejected,
            ),
            account_key: None,
            detail: None,
        })?;
        self.leases
            .run(&effective_cfg.gateway_binding, |lease| {
                let endpoint = effective_cfg.endpoint_for(lease.vendor).to_owned();
                let detail_sink = new_call_detail_sink();
                async move {
                    if lease.vendor != self.bound_vendor {
                        return Err(AttemptFailure {
                            kind: FailureKind::Rejected,
                            committed: false,
                            detail: Some("leased account vendor differs from the provider's bound vendor".to_owned()),
                        });
                    }
                    let ctx = WireCtx {
                        http: &self.http,
                        endpoint: &endpoint,
                        lease: &lease,
                        cfg: effective_cfg,
                        detail_sink: &detail_sink,
                        strict_completion,
                    };
                    self.wire
                        .open_chat(&ctx, request)
                        .await
                        .map(|stream| (stream, detail_sink.clone()))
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
        let generation = effective_generation(
            GenerationOverrides {
                max_tokens: effective_cfg.max_tokens,
                temperature_percent: effective_cfg.temperature_percent,
                reasoning_effort: effective_cfg.reasoning_effort.take(),
            },
            effective_cfg.context_limit_tokens,
            request.generation.as_ref(),
        );
        effective_cfg.max_tokens = generation.max_tokens;
        effective_cfg.temperature_percent = generation.temperature_percent;
        effective_cfg.reasoning_effort = generation.reasoning_effort;
        if force_reasoning && effective_cfg.reasoning_effort.is_none() {
            effective_cfg.reasoning_effort = Some("medium".to_owned());
        }
        self.open_chat_stream_call(&effective_cfg, &request, false)
            .await
            .map(|stream| stream.events)
            .map_err(|error| {
                log_gateway_call_error(&error);
                GatewayCallError::into_llm_error(error)
            })
    }
}
