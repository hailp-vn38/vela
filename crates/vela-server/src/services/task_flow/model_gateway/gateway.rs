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

    /// The agent route is strict: a stream that ends before its completion is a failure.
    pub(in crate::services::task_flow) async fn open(
        &self,
        request: &LlmRequest,
    ) -> Result<GatewayCallStream, GatewayCallError> {
        let mode = CallMode {
            strict_completion: true,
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
    };
    // OAuth wire errors may quote arbitrary upstream bodies. Only surface the classified kind.
    super::observe::CallFailure::new(
        kind,
        health,
        Some(format!("gateway call failed ({:?})", error.kind)),
    )
}

/// A refusal before any account is leased means the catalog does not serve the model (G5), so
/// the agent sees the provider as unavailable.
pub(super) fn model_call_error(error: GatewayCallError) -> super::observe::CallFailure {
    use ::llm_gateway::{FailureKind, GatewayCallErrorKind};
    use orchestrator::GatewayError;

    let refused_before_lease = error.account_key.is_none()
        && error.detail.is_none()
        && matches!(
            error.kind,
            GatewayCallErrorKind::Attempt(FailureKind::Rejected)
        );
    if refused_before_lease {
        return super::observe::CallFailure::new(GatewayError::NotConfigured, None, None);
    }
    call_error(error)
}
