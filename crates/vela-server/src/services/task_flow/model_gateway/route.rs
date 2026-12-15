use orchestrator::{GatewayError, ModelProvider, ModelRequest};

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
    gateway::{GatewayModelRoute, GatewayRoute, call_error, model_call_error},
    observe::CallFailure,
};

pub(super) enum Route {
    /// A legacy `llm_gateway` row bound to a pool or account.
    Gateway(Box<GatewayRoute>),
    /// A `gateway:<model ref>` entry.
    GatewayModel(Box<GatewayModelRoute>),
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
        let (identity, route) = if let Some(model) = &entry.gateway_model {
            let route = GatewayModelRoute::new(model, entry, context)
                .map(|route| Self::GatewayModel(Box::new(route)))
                .unwrap_or(Self::Unavailable);
            (
                serde_json::json!(["gateway", model.to_string(), endpoint]),
                route,
            )
        } else {
            let identity = serde_json::json!([entry.adapter, entry.model, endpoint, binding]);
            let route = if binding.is_some() {
                GatewayRoute::new(entry, context)
                    .map(|route| Self::Gateway(Box::new(route)))
                    .unwrap_or(Self::Unavailable)
            } else {
                DirectRoute::new(entry)
                    .map(Self::Direct)
                    .unwrap_or(Self::Unavailable)
            };
            (identity, route)
        };
        let fingerprint = super::super::skills::sha256_hex(identity.to_string().as_bytes());
        let provider = ModelProvider::new(entry.provider_ref.clone(), fingerprint);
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
                let mut wire_request = llm_request(request);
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
            Self::GatewayModel(route) => route
                .open(&llm_request(request))
                .await
                .map_err(model_call_error),
            Self::Direct(route) => {
                let events = route
                    .open(http, request.model_id.trim(), llm_request(request))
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
