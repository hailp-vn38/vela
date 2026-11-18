use std::time::Duration;

use crate::{
    providers::llm::{LlmError, LlmOutput, LlmRequest, ReferenceImage},
    services::llm_gateway::{
        AttemptFailure, FailureKind, GatewayBinding, GatewayCallError, GatewayLease, GatewayVendor,
    },
};

use super::super::{
    muse::workflow::run_chat_turn_once, wire_anthropic, wire_codex, wire_gemini, wire_openai,
};
use super::{LlmGatewayProvider, MAX_POOL_FAILOVER_ATTEMPTS, WireError};

impl LlmGatewayProvider {
    async fn dispatch_vision_wire(
        &self,
        endpoint: &str,
        lease: &GatewayLease,
        prompt: &str,
        image_bytes: &[u8],
        mime_type: &str,
    ) -> Result<LlmOutput, WireError> {
        match lease.vendor {
            GatewayVendor::Anthropic => {
                wire_anthropic::execute_vision(
                    &self.http,
                    endpoint,
                    lease,
                    &self.config,
                    prompt,
                    image_bytes,
                    mime_type,
                )
                .await
            }
            GatewayVendor::OpenaiCodex => {
                wire_codex::execute_vision(
                    &self.http,
                    endpoint,
                    lease,
                    &self.config,
                    prompt,
                    image_bytes,
                    mime_type,
                )
                .await
            }
            GatewayVendor::Gemini => {
                wire_gemini::execute_vision(
                    &self.http,
                    endpoint,
                    lease,
                    &self.config,
                    prompt,
                    image_bytes,
                    mime_type,
                    &self.last_error_detail,
                )
                .await
            }
            GatewayVendor::GithubCopilot => {
                wire_openai::execute_vision(
                    &self.http,
                    endpoint,
                    lease,
                    &self.config,
                    prompt,
                    image_bytes,
                    mime_type,
                )
                .await
            }
            GatewayVendor::Muse => unreachable!("handled above"),
        }
    }

    pub(super) async fn run_vision(
        &self,
        prompt: &str,
        image_bytes: &[u8],
        mime_type: &str,
    ) -> Result<LlmOutput, LlmError> {
        if self.hub.vendor_of(&self.config.gateway_binding) == Some(GatewayVendor::Muse) {
            let lease = self
                .hub
                .acquire_lease(&self.config.gateway_binding)
                .map_err(|_| LlmError::Rejected)?;
            let is_pool = matches!(self.config.gateway_binding, GatewayBinding::Pool(_));
            let max_attempts = if is_pool {
                MAX_POOL_FAILOVER_ATTEMPTS
            } else {
                1
            };
            let timeout = Duration::from_millis(self.config.timeout_ms.max(1_000));
            let ref_img = ReferenceImage {
                bytes: image_bytes.to_vec(),
                mime_type: mime_type.to_owned(),
            };
            let req = LlmRequest::text_turn(prompt.to_owned());
            let started_running = std::sync::atomic::AtomicBool::new(false);
            let text = self
                .execute_muse_with_auth_refresh_and_failover(
                    lease,
                    is_pool,
                    max_attempts,
                    &started_running,
                    |pool| {
                        let req_ref = &req;
                        let img_slice = std::slice::from_ref(&ref_img);
                        async move {
                            run_chat_turn_once(&pool, req_ref, img_slice, timeout, |_| {}).await
                        }
                    },
                )
                .await?;
            return Ok(LlmOutput::Text(text));
        }

        self.hub
            .run(&self.config.gateway_binding, |lease| {
                let endpoint = Self::resolve_endpoint_for(&self.config, &lease).to_owned();
                async move {
                    self.dispatch_vision_wire(&endpoint, &lease, prompt, image_bytes, mime_type)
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
            .map_err(GatewayCallError::into_llm_error)
    }
}
