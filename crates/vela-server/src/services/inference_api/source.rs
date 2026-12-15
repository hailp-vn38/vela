//! Where the provider of a catalog model comes from. A call builds it from the model's row, so an
//! edit or a disable applies to the next call.

use std::sync::Arc;

use super::{InferenceError, catalog::ApiModel};
use crate::{
    providers::{
        ProviderBuildContext,
        llm::{GatewayLlmProvider, LlmGatewayConfig, LlmProvider, gateway::TimeoutProfile},
    },
    services::llm_gateway::GatewayModel,
};

/// Supplies the provider that serves one catalog model.
pub trait ModelProviderSource: Send + Sync {
    fn provider_for(&self, model: &ApiModel) -> Result<Arc<dyn LlmProvider>, InferenceError>;
}

/// The production source: the `gateway:` provider of the model, built from its row.
pub(super) struct GatewayModelSource {
    context: ProviderBuildContext,
}

impl GatewayModelSource {
    pub(super) fn new(context: ProviderBuildContext) -> Self {
        Self { context }
    }
}

impl ModelProviderSource for GatewayModelSource {
    fn provider_for(&self, model: &ApiModel) -> Result<Arc<dyn LlmProvider>, InferenceError> {
        let config = gateway_config(&model.row);
        let provider = GatewayLlmProvider::new(&model.row.settings.model_ref, &config, &self.context)
            .map_err(|_| InferenceError::Unavailable)?;
        Ok(Arc::new(provider))
    }
}

/// The call config of a row. Limits and generation defaults are read from the row by the facade
/// on each call, so only the timeouts, tags and Muse concurrency are set here.
fn gateway_config(row: &GatewayModel) -> LlmGatewayConfig {
    let settings = &row.settings;
    LlmGatewayConfig {
        gateway_binding: settings.model_ref.binding(),
        model: settings.model_ref.model().to_owned(),
        base_url: None,
        timeout_ms: crate::config::defaults::default_llm_timeout_ms(),
        timeout_profile: settings
            .timeout_profile
            .as_deref()
            .and_then(TimeoutProfile::parse),
        first_byte_ms: settings.first_byte_ms.map(u64::from),
        idle_ms: settings.idle_ms.map(u64::from),
        max_total_ms: settings.max_total_ms.map(u64::from),
        max_tokens: settings.max_tokens,
        context_limit_tokens: settings.context_limit_tokens,
        reasoning_effort: settings.reasoning_effort.clone(),
        temperature_percent: settings.temperature_percent,
        tags: Some(settings.tags.clone()),
        account_concurrency: settings
            .options_json
            .as_deref()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
            .and_then(|options| options.get("account_concurrency")?.as_u64())
            .and_then(|value| usize::try_from(value).ok()),
        cdp_port: None,
        headless: None,
    }
}
