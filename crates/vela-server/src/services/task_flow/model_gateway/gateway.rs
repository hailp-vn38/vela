use super::super::agent_settings::ResolvedLlmProvider;
use crate::{
    config::LlmGatewayConfig,
    providers::{
        ProviderBuildContext,
        llm::{LlmError, LlmGatewayProvider, LlmRequest, gateway::provider::GatewayCallStream},
    },
    services::llm_gateway::GatewayCallError,
};

/// Lease-backed transport shared by both generations of the agent runtime.
pub(in crate::services::task_flow) struct GatewayRoute {
    pub(in crate::services::task_flow) config: LlmGatewayConfig,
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
