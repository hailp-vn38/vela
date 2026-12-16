use super::super::agent_settings::ResolvedLlmProvider;
use crate::providers::{
    ProviderBuildContext,
    gateway_llm::GatewayLlmProvider,
    llm::{LlmError, LlmRequest},
};
use ::llm_gateway::{CallMode, GatewayCallError, GatewayCallStream, ModelRef};

/// Route for a `gateway:` entry. The facade reads the model's catalog row on every call.
pub(in crate::services::task_flow) struct GatewayModelRoute {
    provider: GatewayLlmProvider,
}

impl GatewayModelRoute {
    pub(in crate::services::task_flow) fn new(
        model: &ModelRef,
        resolved: &ResolvedLlmProvider,
        build_context: &ProviderBuildContext,
    ) -> Result<Self, LlmError> {
        let config = resolved.gateway_config(model);
        Ok(Self {
            provider: GatewayLlmProvider::new(model, &config, build_context)?,
        })
    }

    /// The agent route is strict: a stream that ends before its completion is a failure. It also
    /// merges the request's overrides verbatim, as the route did before the gateway provider.
    pub(in crate::services::task_flow) async fn open(
        &self,
        request: &LlmRequest,
    ) -> Result<GatewayCallStream, GatewayCallError> {
        let mode = CallMode {
            strict_completion: true,
            verbatim_overrides: true,
            ..CallMode::default()
        };
        self.provider.open_chat_stream_call(request, mode).await
    }
}

/// The agent route's failure for a gateway error. It reads the one classification the
/// `gateway:` provider reads too (`LlmError::from`), so both send the same health signal.
pub(super) fn call_error(error: GatewayCallError) -> super::observe::CallFailure {
    let kind = error.kind;
    let mut failure = super::observe::CallFailure::from(LlmError::from(error));
    // OAuth wire errors may quote arbitrary upstream bodies. Only surface the classified kind.
    failure.detail = Some(format!("gateway call failed ({kind:?})"));
    failure
}

/// A refusal of a model the catalog does not serve (G5) makes the agent see the provider as
/// unavailable. Any other refusal, such as a pinned account that is gone, is a plain call error.
pub(super) fn model_call_error(error: GatewayCallError) -> super::observe::CallFailure {
    use ::llm_gateway::GatewayCallErrorKind;
    use orchestrator::GatewayError;

    if matches!(error.kind, GatewayCallErrorKind::Refused) {
        return super::observe::CallFailure::new(GatewayError::NotConfigured, None, None);
    }
    call_error(error)
}
