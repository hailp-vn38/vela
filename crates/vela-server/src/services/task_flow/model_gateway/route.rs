use orchestrator::{GatewayError, ModelProvider, ModelRequest};
use sha2::{Digest, Sha256};

use crate::{
    providers::{
        ProviderBuildContext,
        llm::{
            LlmError,
            gateway::provider::{GatewayCallStream, new_call_detail_sink},
        },
    },
    services::provider::health::HealthSignalKind,
};

use super::{
    super::agent_settings::ResolvedLlmProvider,
    convert::llm_request,
    direct::DirectRoute,
    gateway::{GatewayRoute, call_error},
    observe::CallFailure,
};

pub(super) enum Route {
    Gateway(Box<GatewayRoute>),
    Direct(DirectRoute),
    Unavailable,
}

impl Route {
    pub(super) fn from_catalog(
        entry: &ResolvedLlmProvider,
        context: &ProviderBuildContext,
    ) -> (ModelProvider, Self) {
        let binding = entry
            .gateway_binding()
            .map(|binding| binding.as_config_string());
        let endpoint = url::Url::parse(&entry.base_url).ok().map(|mut url| {
            // User information and query credentials are outside the route identity.
            let _ = url.set_username("");
            let _ = url.set_password(None);
            url.set_query(None);
            url.set_fragment(None);
            url
        });
        let fingerprint = serde_json::json!([entry.adapter, entry.model, endpoint, binding]);
        let fingerprint = Sha256::digest(fingerprint.to_string())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let provider = ModelProvider::new(entry.provider_ref.clone(), fingerprint);
        let route = if binding.is_some() {
            GatewayRoute::new(entry, context)
                .map(|route| Self::Gateway(Box::new(route)))
                .unwrap_or(Self::Unavailable)
        } else {
            DirectRoute::new(entry)
                .map(Self::Direct)
                .unwrap_or(Self::Unavailable)
        };
        (provider, route)
    }

    pub(super) async fn open(
        &self,
        http: &reqwest::Client,
        request: &ModelRequest,
    ) -> Result<GatewayCallStream, CallFailure> {
        match self {
            Self::Gateway(route) => {
                let mut config = route.config.clone();
                let mut wire_request = llm_request(request, true);
                let generation = wire_request.generation.take().unwrap_or_default();
                config.model = request.model_id.trim().to_owned();
                config.max_tokens = generation.max_tokens.or(config.max_tokens);
                config.reasoning_effort = generation.reasoning_effort.or(config.reasoning_effort);
                config.temperature_percent = generation
                    .temperature_percent
                    .or(config.temperature_percent);
                route
                    .open(&config, &wire_request, true)
                    .await
                    .map_err(call_error)
            }
            Self::Direct(route) => {
                let events = route
                    .open(http, request.model_id.trim(), llm_request(request, false))
                    .await
                    .map_err(CallFailure::from)?;
                Ok(GatewayCallStream {
                    events,
                    account_key: None,
                    detail_sink: new_call_detail_sink(),
                })
            }
            Self::Unavailable => Err(CallFailure::new(GatewayError::NotConfigured, None, None)),
        }
    }
}

impl From<LlmError> for CallFailure {
    fn from(error: LlmError) -> Self {
        let health = crate::providers::llm::metered::classify(&error);
        let mapped = match error {
            LlmError::RateLimited { retry_after_secs } => {
                GatewayError::RateLimited { retry_after_secs }
            }
            LlmError::Unauthorized => GatewayError::Auth,
            LlmError::Timeout => GatewayError::Timeout,
            LlmError::Transient => GatewayError::Provider,
            LlmError::Rejected | LlmError::UnsupportedCapability(_) => GatewayError::InvalidRequest,
            LlmError::Failed | LlmError::ToolOutcomeUnknown => GatewayError::Protocol,
        };
        let health = health.or_else(|| {
            (mapped == GatewayError::Protocol).then_some(HealthSignalKind::UpstreamError)
        });
        Self::new(mapped, health, None)
    }
}
