use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use crate::{
    providers::llm::{LlmError, LlmOutput, LlmRequest, ReferenceImage},
    services::llm_gateway::{AttemptFailure, FailureKind, GatewayCallError, GatewayVendor},
};

use super::super::{
    muse::workflow::run_chat_turn_once,
    wire::{WireCtx, adapter_for},
};
use super::{
    LlmGatewayProvider, gateway_call_error_from_llm, log_gateway_call_error, new_call_detail_sink,
};

impl LlmGatewayProvider {
    pub(crate) async fn run_vision_call(
        &self,
        prompt: &str,
        image_bytes: &[u8],
        mime_type: &str,
    ) -> Result<LlmOutput, GatewayCallError> {
        if self.leases.vendor_of(&self.config.gateway_binding) == Some(GatewayVendor::Muse) {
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

        self.leases
            .run(&self.config.gateway_binding, |lease| {
                let endpoint = Self::resolve_endpoint_for(&self.config, &lease).to_owned();
                let detail_sink = new_call_detail_sink();
                async move {
                    let Some(adapter) = adapter_for(lease.vendor) else {
                        return Err(AttemptFailure {
                            kind: FailureKind::Fatal,
                            committed: false,
                            detail: Some(
                                "no HTTP wire adapter for selected gateway vendor".to_owned(),
                            ),
                        });
                    };
                    let ctx = WireCtx {
                        http: &self.http,
                        endpoint: &endpoint,
                        lease: &lease,
                        cfg: &self.config,
                        detail_sink: &detail_sink,
                    };
                    adapter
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
