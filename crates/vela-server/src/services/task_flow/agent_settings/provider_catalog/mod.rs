//! LLM and TTS provider catalog discovery from the SQLite `providers` table, Gateway Models and
//! resident TTS runtimes.

mod discovery;
mod gateway_models;
mod resolved;
mod speech;

use crate::config::OrchestratorSectionConfig;

use super::specs::{AgentSpec, find_agent_spec};

pub use discovery::resolve_llm_provider_catalog;
pub use gateway_models::{disabled_gateway_entries, gateway_model_entries};
pub use resolved::ResolvedLlmProvider;

const UNCONFIGURED_PROVIDER_REF: &str = "server:unconfigured";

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

/// Stands in for the server default LLM while the server has none that can chat. The orchestrator
/// needs a provider for every agent; calls to this one fail as "not configured".
pub fn unconfigured_provider(cfg: &OrchestratorSectionConfig) -> ResolvedLlmProvider {
    ResolvedLlmProvider {
        provider_ref: UNCONFIGURED_PROVIDER_REF.to_owned(),
        name: "unconfigured".to_owned(),
        source: "server",
        adapter: "unavailable".to_owned(),
        model: "unconfigured".to_owned(),
        base_url: String::new(),
        api_key: None,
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
