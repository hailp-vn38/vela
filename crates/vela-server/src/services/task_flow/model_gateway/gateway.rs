use super::super::agent_settings::ResolvedLlmProvider;
use crate::providers::{ProviderBuildContext, gateway_llm::GatewayLlmProvider, llm::{LlmError, LlmRequest}};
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

pub(super) fn call_error(error: GatewayCallError) -> super::observe::CallFailure {
    use ::llm_gateway::{FailureKind, GatewayCallErrorKind, NoLease};
    use crate::services::provider::health::HealthSignalKind;
    use orchestrator::GatewayError;

    let (kind, health) = match error.kind {
        GatewayCallErrorKind::NoLease(NoLease::CoolingDown) => (
            GatewayError::RateLimited {
                retry_after_secs: None,
            },
            Some(HealthSignalKind::RateLimited),
        ),
        GatewayCallErrorKind::NoLease(NoLease::NeedsReauth)
        | GatewayCallErrorKind::Attempt(FailureKind::Unauthorized) => {
            (GatewayError::Auth, Some(HealthSignalKind::Unauthorized))
        }
        GatewayCallErrorKind::NoLease(NoLease::Unavailable)
        | GatewayCallErrorKind::Attempt(FailureKind::Transient) => (
            GatewayError::Provider,
            Some(HealthSignalKind::UpstreamError),
        ),
        GatewayCallErrorKind::Attempt(FailureKind::Fatal) => (GatewayError::Provider, None),
        GatewayCallErrorKind::Attempt(FailureKind::RateLimited { retry_after_secs }) => (
            GatewayError::RateLimited { retry_after_secs },
            Some(HealthSignalKind::RateLimited),
        ),
        GatewayCallErrorKind::Attempt(FailureKind::Rejected) => {
            (GatewayError::InvalidRequest, None)
        }
        GatewayCallErrorKind::Refused => (GatewayError::NotConfigured, None),
    };
    // OAuth wire errors may quote arbitrary upstream bodies. Only surface the classified kind.
    super::observe::CallFailure::new(
        kind,
        health,
        Some(format!("gateway call failed ({:?})", error.kind)),
    )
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
