use super::super::agent_settings::ResolvedLlmProvider;
use crate::{
    config::LlmGatewayConfig,
    providers::{
        ProviderBuildContext,
        llm::{
            GatewayLlmProvider, LlmError, LlmGatewayProvider, LlmRequest,
            gateway::provider::GatewayCallStream,
        },
    },
    services::llm_gateway::{CallMode, GatewayCallError, ModelRef},
};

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

/// Lease-backed transport for providers bound to an LLM gateway.
pub(in crate::services::task_flow) struct GatewayRoute {
    pub(super) config: LlmGatewayConfig,
    provider: LlmGatewayProvider,
}

impl GatewayRoute {
    pub(in crate::services::task_flow) fn new(
        resolved: &ResolvedLlmProvider,
        build_context: &ProviderBuildContext,
    ) -> Result<Self, LlmError> {
        let Some(gateway_binding) = resolved.gateway_binding() else {
            return Err(LlmError::Failed);
        };
        let default_for_binding = build_context
            .gateway
            .vendor_of(&gateway_binding)
            .unwrap_or(crate::services::llm_gateway::GatewayVendor::OpenaiCodex)
            .default_base_url();
        let default_openai = crate::config::defaults::default_openai_base_url();
        let base_url = (!resolved.base_url.trim().is_empty())
            .then(|| url::Url::parse(&resolved.base_url))
            .transpose()
            .map_err(|_| LlmError::Failed)?
            .filter(|u| {
                let trimmed = u.as_str().trim_end_matches('/');
                trimmed != default_for_binding.trim_end_matches('/')
                    && !(resolved.adapter == "openai" && *u == default_openai)
            });
        let base_config = LlmGatewayConfig {
            gateway_binding: gateway_binding.clone(),
            model: resolved.model.clone(),
            base_url,
            timeout_ms: resolved.timeout_ms.max(1_000),
            timeout_profile: resolved.timeout_profile,
            first_byte_ms: resolved.first_byte_ms,
            idle_ms: resolved.idle_ms,
            max_total_ms: resolved.max_total_ms,
            max_tokens: Some(resolved.clamped_max_tokens()),
            context_limit_tokens: Some(resolved.clamped_context_limit_tokens()),
            reasoning_effort: resolved.reasoning_effort.clone(),
            temperature_percent: resolved.temperature_percent,
            tags: Some(resolved.tags.clone()),
            account_concurrency: resolved
                .muse_options
                .as_ref()
                .map(|o| o.account_concurrency),
            cdp_port: None,
            headless: None,
        };
        let provider = LlmGatewayProvider::from_config_with_context(&base_config, build_context)?;
        Ok(Self {
            config: base_config,
            provider,
        })
    }

    pub(in crate::services::task_flow) async fn open(
        &self,
        config: &LlmGatewayConfig,
        request: &LlmRequest,
        strict_completion: bool,
    ) -> Result<GatewayCallStream, GatewayCallError> {
        self.provider
            .open_chat_stream_call(config, request, strict_completion)
            .await
    }
}

pub(super) fn call_error(error: GatewayCallError) -> super::observe::CallFailure {
    use crate::services::llm_gateway::{FailureKind, GatewayCallErrorKind, NoLease};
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
    use crate::services::llm_gateway::{FailureKind, GatewayCallErrorKind};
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
