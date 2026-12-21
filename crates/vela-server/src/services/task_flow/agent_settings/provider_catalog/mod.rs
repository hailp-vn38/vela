//! LLM and TTS provider catalog discovery from `[orchestrator]`, the SQLite `providers` table,
//! Gateway Models and resident TTS runtimes.

mod discovery;
mod gateway_models;
mod resolved;
mod speech;

use crate::config::{OrchestratorSectionConfig, SecretString};

use super::DEFAULT_ORCHESTRATOR_PROVIDER_REF;
use super::specs::{AgentSpec, find_agent_spec};

pub use discovery::resolve_llm_provider_catalog;
pub use gateway_models::{disabled_gateway_entries, gateway_model_entries};
pub use resolved::ResolvedLlmProvider;

pub fn find_provider_by_tag<'a>(
    catalog: &'a [ResolvedLlmProvider],
    tag: &str,
) -> Option<&'a ResolvedLlmProvider> {
    catalog.iter().find(|p| p.supports_tag(tag))
}

/// Whether a saved provider ref may still be shown as a choice: a provider in `catalog`, or a
/// disabled Gateway Model (`retained_refs`), which routing never picks.
pub fn is_known_provider_ref(
    catalog: &[ResolvedLlmProvider],
    retained_refs: &[String],
    pref: &str,
) -> bool {
    catalog.iter().any(|p| p.provider_ref == pref) || retained_refs.iter().any(|r| r == pref)
}

pub(crate) fn agent_supports_provider(agent_id: &str, provider: &ResolvedLlmProvider) -> bool {
    let allowed = find_agent_spec(agent_id).map_or(
        &["chat", "reasoning"][..],
        AgentSpec::allowed_capability_tags,
    );
    allowed.iter().any(|tag| provider.supports_tag(tag))
}

pub fn default_orchestrator_provider(cfg: &OrchestratorSectionConfig) -> ResolvedLlmProvider {
    ResolvedLlmProvider {
        provider_ref: DEFAULT_ORCHESTRATOR_PROVIDER_REF.to_owned(),
        name: cfg.model.clone(),
        source: "config",
        adapter: "openai".to_owned(),
        model: cfg.model.clone(),
        base_url: cfg.endpoint.clone(),
        api_key: (!cfg.api_key.trim().is_empty()).then(|| SecretString::new(cfg.api_key.clone())),
        timeout_ms: cfg.request_timeout_ms,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: cfg.max_output_tokens,
        context_limit_tokens: cfg.context_limit_tokens,
        reasoning_effort: None,
        temperature_percent: None,
        tags: vec!["chat".to_owned()],
        gateway_model: None,
    }
}
