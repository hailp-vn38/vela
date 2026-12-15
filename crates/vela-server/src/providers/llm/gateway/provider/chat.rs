use crate::{
    providers::llm::{
        GenerationOverrides, LlmError, LlmEventStream, LlmRequest, effective_generation,
    },
    services::llm_gateway::GatewayCallError,
};

use super::super::config::LlmGatewayConfig;
use super::{GatewayCallStream, GatewayHttpProvider, log_gateway_call_error};

impl GatewayHttpProvider {
    pub(crate) async fn open_chat_stream_call(
        &self,
        effective_cfg: &LlmGatewayConfig,
        request: &LlmRequest,
        strict_completion: bool,
    ) -> Result<GatewayCallStream, GatewayCallError> {
        let options = self.call_options(effective_cfg, strict_completion);
        self.gateway
            .open_chat_on_binding(&effective_cfg.gateway_binding, request, &options)
            .await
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
                LlmError::from(error)
            })
    }
}
