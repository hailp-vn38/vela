//! Agent catalog entries for `llm_gateway_models`: one `gateway:<model ref>` entry per enabled row.

use crate::{
    config::OrchestratorSectionConfig, providers::llm::timeout::TimeoutProfile,
    services::task_flow::TaskFlowContext,
};
use ::llm_gateway::{GatewayModel, GatewayModels};

use super::ResolvedLlmProvider;

/// The catalog entries for the enabled rows of `llm_gateway_models`. Without a database there are
/// none.
pub async fn gateway_model_entries(
    database: &crate::database::Database,
    orch_cfg: &OrchestratorSectionConfig,
) -> Vec<ResolvedLlmProvider> {
    entries_where_enabled(database, orch_cfg, true).await
}

/// The entries of the disabled rows of `llm_gateway_models`. Routing never sees them; the web lists
/// them, marked `disabled`, so a saved choice of one still shows.
pub async fn disabled_gateway_entries(
    database: &crate::database::Database,
    orch_cfg: &OrchestratorSectionConfig,
) -> Vec<ResolvedLlmProvider> {
    entries_where_enabled(database, orch_cfg, false).await
}

/// The entries of the rows whose switch is `enabled`. A failed read logs and yields none.
async fn entries_where_enabled(
    database: &crate::database::Database,
    orch_cfg: &OrchestratorSectionConfig,
    enabled: bool,
) -> Vec<ResolvedLlmProvider> {
    let models = match GatewayModels::new(Some(database.pool().clone()))
        .list()
        .await
    {
        Ok(models) => models,
        Err(error) => {
            tracing::warn!(
                subsystem = "agent_settings",
                event = "gateway_models_read_failed",
                enabled,
                error = %error,
                "could not read the LLM Gateway models"
            );
            return Vec::new();
        }
    };
    models
        .iter()
        .filter(|model| model.settings.enabled == enabled)
        .map(|model| gateway_model_entry(model, orch_cfg))
        .collect()
}

pub(super) async fn collect_gateway_models(
    context: &TaskFlowContext,
    orch_cfg: &OrchestratorSectionConfig,
    out: &mut Vec<ResolvedLlmProvider>,
) {
    if let Some(database) = &context.database {
        out.extend(gateway_model_entries(database, orch_cfg).await);
    }
}

/// The catalog entry for one row. Its limits and tags come from the row; the timeout fallback and
/// the generation defaults come from the orchestrator, as they do for every other entry.
pub(super) fn gateway_model_entry(
    model: &GatewayModel,
    orch_cfg: &OrchestratorSectionConfig,
) -> ResolvedLlmProvider {
    let settings = &model.settings;
    let model_ref = settings.model_ref.clone();
    ResolvedLlmProvider {
        provider_ref: crate::providers::gateway_model::gateway_model_key(&model_ref),
        name: settings.display_name.clone(),
        source: "gateway",
        adapter: "gateway".to_owned(),
        model: model_ref.model().to_owned(),
        base_url: String::new(),
        api_key: None,
        timeout_ms: orch_cfg.request_timeout_ms,
        timeout_profile: settings
            .timeout_profile
            .as_deref()
            .and_then(TimeoutProfile::parse),
        first_byte_ms: settings.first_byte_ms.map(u64::from),
        idle_ms: settings.idle_ms.map(u64::from),
        max_total_ms: settings.max_total_ms.map(u64::from),
        max_tokens: settings.max_tokens.unwrap_or(orch_cfg.max_output_tokens),
        context_limit_tokens: settings
            .context_limit_tokens
            .map_or(orch_cfg.context_limit_tokens, |limit| limit as usize),
        reasoning_effort: settings.reasoning_effort.clone(),
        temperature_percent: settings.temperature_percent,
        tags: settings.tags.clone(),
        gateway_model: Some(model_ref),
    }
}

#[cfg(test)]
#[path = "gateway_models_tests.rs"]
mod tests;
