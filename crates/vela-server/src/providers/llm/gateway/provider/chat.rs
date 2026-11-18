use crate::{
    providers::llm::{LlmError, LlmEventStream, LlmRequest},
    services::llm_gateway::{
        AttemptFailure, FailureKind, GatewayCallError, GatewayCallErrorKind, GatewayVendor,
    },
};

use super::super::{
    config::LlmGatewayConfig,
    wire::{WireCtx, adapter_for},
};
use super::{GatewayCallStream, LlmGatewayProvider, log_gateway_call_error, new_call_detail_sink};

impl LlmGatewayProvider {
    pub(crate) async fn open_chat_stream_call(
        &self,
        effective_cfg: &LlmGatewayConfig,
        request: &LlmRequest,
    ) -> Result<GatewayCallStream, GatewayCallError> {
        if self.leases.vendor_of(&effective_cfg.gateway_binding) == Some(GatewayVendor::Muse) {
            let detail_sink = new_call_detail_sink();
            let events = self.spawn_muse_chat_stream(effective_cfg, request);
            return Ok(GatewayCallStream {
                events,
                account_key: None,
                detail_sink,
            });
        }

        self.leases
            .run(&effective_cfg.gateway_binding, |lease| {
                let endpoint = Self::resolve_endpoint_for(effective_cfg, &lease).to_owned();
                let detail_sink = new_call_detail_sink();
                async move {
                    let Some(adapter) = adapter_for(lease.vendor) else {
                        return Err(AttemptFailure {
                            kind: FailureKind::Fatal,
                            committed: false,
                            detail: Some("no HTTP wire adapter for selected gateway vendor".to_owned()),
                        });
                    };
                    let ctx = WireCtx {
                        http: &self.http,
                        endpoint: &endpoint,
                        lease: &lease,
                        cfg: effective_cfg,
                        detail_sink: &detail_sink,
                    };
                    adapter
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
