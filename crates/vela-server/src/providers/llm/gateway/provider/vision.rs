use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use crate::{
    providers::llm::{LlmError, LlmOutput, LlmRequest, ReferenceImage},
    services::llm_gateway::{
        AttemptFailure, FailureKind, GatewayCallError, GatewayLease, GatewayVendor,
    },
};

use super::super::{
    muse::workflow::run_chat_turn_once, wire_anthropic, wire_codex, wire_gemini, wire_openai,
};
use super::{
    LlmGatewayProvider, WireError, gateway_call_error_from_llm, log_gateway_call_error,
    new_call_detail_sink, take_call_detail,
};

impl LlmGatewayProvider {
    async fn dispatch_vision_wire(
        &self,
        endpoint: &str,
        lease: &GatewayLease,
        prompt: &str,
        image_bytes: &[u8],
        mime_type: &str,
        detail_sink: &super::CallDetailSink,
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
                    detail_sink,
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

    pub(crate) async fn run_vision_call(
        &self,
        prompt: &str,
        image_bytes: &[u8],
        mime_type: &str,
    ) -> Result<LlmOutput, GatewayCallError> {
        if self.hub.vendor_of(&self.config.gateway_binding) == Some(GatewayVendor::Muse) {
            let timeout = Duration::from_millis(self.config.timeout_ms.max(1_000));
            let ref_img = ReferenceImage {
                bytes: image_bytes.to_vec(),
                mime_type: mime_type.to_owned(),
            };
            let req = LlmRequest::text_turn(prompt.to_owned());
            let started_running = Arc::new(AtomicBool::new(false));
            let started_flag = Arc::clone(&started_running);
            let text = self
                .run_muse_operation(&self.config.gateway_binding, started_running, |pool| {
                    let req_ref = &req;
                    let img_slice = std::slice::from_ref(&ref_img);
                    let started_flag = Arc::clone(&started_flag);
                    async move {
                        run_chat_turn_once(&pool, req_ref, img_slice, timeout, |signal| {
                            if matches!(
                                signal,
                                super::super::muse::workflow::ChatSignal::Activity
                                    | super::super::muse::workflow::ChatSignal::Delta(_)
                            ) {
                                started_flag.store(true, Ordering::Relaxed);
                            }
                        })
                        .await
                    }
                })
                .await
                .map_err(gateway_call_error_from_llm)?;
            return Ok(LlmOutput::Text(text));
        }

        self.hub
            .run(&self.config.gateway_binding, |lease| {
                let endpoint = Self::resolve_endpoint_for(&self.config, &lease).to_owned();
                let detail_sink = new_call_detail_sink();
                async move {
                    self.dispatch_vision_wire(
                        &endpoint,
                        &lease,
                        prompt,
                        image_bytes,
                        mime_type,
                        &detail_sink,
                    )
                    .await
                    .map_err(|error| AttemptFailure {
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
                        detail: take_call_detail(&detail_sink),
                    })
                }
            })
            .await
            .map(|outcome| outcome.value)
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
