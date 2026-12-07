//! Agent definition the server-owned recipes need beyond the recipe roots (which `orchestrator`
//! creates itself): the sub-agent its Agent Steps delegate to.

use orchestrator::{AgentDefinition, AgentMode};

use super::TaskFlowError;
use super::recipes::{PLAYLIST_COMPLETION_TOOL, PLAYLIST_DOMAIN_SELECTOR};

/// The selector calls its completion tool once and then answers; the rest is retry room.
const SELECTOR_MAX_STEPS: u32 = 4;
const SELECTOR_CONTEXT_LIMIT_TOKENS: usize = 32_000;

/// Selector sub-agent of the playlist recipe. It reuses `daily_root`'s provider and model.
pub(super) fn playlist_selector_agent(
    agents: &[AgentDefinition],
) -> Result<AgentDefinition, TaskFlowError> {
    let daily_root = agents
        .iter()
        .find(|agent| agent.id == "daily_root")
        .ok_or_else(|| {
            TaskFlowError::Config("daily_root agent is unavailable for recipe classifier".into())
        })?;
    let mut selector = AgentDefinition::new(
        PLAYLIST_DOMAIN_SELECTOR,
        daily_root.provider_id.clone(),
        daily_root.model_id.clone(),
    )
    .with_mode(AgentMode::Subagent)
    .with_description("Selects a Wiki source domain and topic for a playlist recipe")
    .with_instructions(format!(
        "You classify playlist sources into a Wiki domain and topic. Use only `{PLAYLIST_COMPLETION_TOOL}` as your completion tool. After calling it, return its canonical JSON output as your entire final response, with no prose or markdown. The delegated user message contains the allowed domains and task details."
    ))
    .with_allowed_tools([PLAYLIST_COMPLETION_TOOL])
    .with_steps(SELECTOR_MAX_STEPS)
    .with_context_limit_tokens(SELECTOR_CONTEXT_LIMIT_TOKENS);
    selector.limits = daily_root.limits.clone();
    Ok(selector)
}
