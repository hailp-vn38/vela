use crate::{
    providers::llm::{LlmError, LlmOutput},
    services::llm_gateway::{AttemptFailure, FailureKind, GatewayCallError},
};

use super::super::wire::WireCtx;
use super::{GatewayHttpProvider, log_gateway_call_error, new_call_detail_sink};

impl GatewayHttpProvider {
    pub(crate) async fn run_vision_call(
        &self,
        prompt: &str,
        image_bytes: &[u8],
        mime_type: &str,
    ) -> Result<LlmOutput, GatewayCallError> {
        self.ensure_bound_vendor().map_err(|_| GatewayCallError {
            kind: crate::services::llm_gateway::GatewayCallErrorKind::Attempt(
                FailureKind::Rejected,
            ),
            account_key: None,
            detail: None,
        })?;
        self.leases
            .run(&self.config.gateway_binding, |lease| {
                let endpoint = self.config.endpoint_for(lease.vendor).to_owned();
                let detail_sink = new_call_detail_sink();
                async move {
                    if lease.vendor != self.bound_vendor {
                        return Err(AttemptFailure {
                            kind: FailureKind::Rejected,
                            committed: false,
                            detail: Some(
                                "leased account vendor differs from the provider's bound vendor"
                                    .to_owned(),
                            ),
                        });
                    }
                    let ctx = WireCtx {
                        http: &self.http,
                        endpoint: &endpoint,
                        lease: &lease,
                        cfg: &self.config,
                        detail_sink: &detail_sink,
                        strict_completion: false,
                    };
                    self.wire
                        .vision(&ctx, prompt, image_bytes, mime_type)
                        .await
                        .map(|output| (output, detail_sink.clone()))
                }
            })
            .await
            .map(|outcome| outcome.value.0)
    }

    pub(super) async fn run_vision(
        &self,
        prompt: &str,
        image_bytes: &[u8],
        mime_type: &str,
    ) -> Result<LlmOutput, LlmError> {
        self.run_vision_call(prompt, image_bytes, mime_type)
            .await
            .map_err(|error| {
                log_gateway_call_error(&error);
                GatewayCallError::into_llm_error(error)
            })
    }
}
