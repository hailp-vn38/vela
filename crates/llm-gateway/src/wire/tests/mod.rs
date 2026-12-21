//! Wire tests send each vendor's request through the `Gateway` facade to a fake upstream, one file
//! per vendor. Test names and comparison code come from the provider-level suite unchanged.

mod anthropic;
mod codex;
mod gemini;
mod http;
mod openai;
mod status;
mod strict;

use std::{sync::Arc, time::Duration};

use llm_types::{LlmError, LlmEventStream, LlmOutput, LlmRequest};
use url::Url;

use crate::{
    Gateway, GatewayBinding, GatewayCallError, GatewayCallStream, LlmGatewayHub,
    gateway::CallOptions,
};

/// Read timeout a provider derives from its default limits (first byte 120 s, idle 90 s).
const READ_TIMEOUT: Duration = Duration::from_secs(150);

async fn create_test_hub() -> Arc<LlmGatewayHub> {
    crate::tests::test_hub_with_fakes().await.0
}

/// The model settings a wire test configures.
struct WireConfig {
    gateway_binding: GatewayBinding,
    model: String,
    base_url: Option<Url>,
    max_tokens: Option<u32>,
    temperature_percent: Option<u16>,
    reasoning_effort: Option<String>,
}

/// Stands in for a provider: one binding, its call options and the facade that serves them.
struct WireHarness {
    gateway: Gateway,
    binding: GatewayBinding,
    options: CallOptions,
}

impl WireHarness {
    fn new(hub: &LlmGatewayHub, config: &WireConfig) -> Self {
        let leases = hub.leases();
        let bound_vendor = leases
            .vendor_of(&config.gateway_binding)
            .expect("bound vendor");
        let gateway = Gateway::new(leases, READ_TIMEOUT).expect("gateway");
        Self {
            gateway,
            binding: config.gateway_binding.clone(),
            options: CallOptions {
                bound_vendor,
                model: config.model.clone(),
                base_url: config.base_url.clone(),
                max_tokens: config.max_tokens,
                temperature_percent: config.temperature_percent,
                reasoning_effort: config.reasoning_effort.clone(),
                strict_completion: false,
            },
        }
    }

    async fn stream(&self, request: LlmRequest) -> Result<LlmEventStream, LlmError> {
        self.open_chat_stream_call(&request, false)
            .await
            .map(|stream| stream.events)
            .map_err(LlmError::from)
    }

    async fn open_chat_stream_call(
        &self,
        request: &LlmRequest,
        strict_completion: bool,
    ) -> Result<GatewayCallStream, GatewayCallError> {
        let options = CallOptions {
            strict_completion,
            ..self.options.clone()
        };
        self.gateway
            .open_chat_on_binding(&self.binding, request, &options)
            .await
    }

    async fn vision(&self, prompt: &str, image: &[u8], mime: &str) -> Result<LlmOutput, LlmError> {
        self.gateway
            .vision(&self.binding, prompt, image, mime, &self.options)
            .await
            .map_err(LlmError::from)
    }
}
