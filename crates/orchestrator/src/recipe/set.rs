//! The recipes of one orchestrator and the root agents that run them.
use super::{
    RecipeMetadata, RecipeStepKind, RecipeValidationError, TaskRecipe, validate_recipe_schema,
    validation,
};
use crate::tool::RESERVED_TOOL_NAMES;
use crate::{AgentDefinition, AgentMode, ConfigReason, ErrorCode, OrchestratorError};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

/// Provider alias the recipe runtime answers to.
pub(crate) const RECIPE_PROVIDER: &str = "recipe";
const ROOT_PREFIX: &str = "recipe_";

pub(crate) fn root_agent_id(recipe_id: &str) -> String {
    format!("{ROOT_PREFIX}{recipe_id}")
}

/// Whether `agent_id` names the root agent of a recipe Task.
pub fn is_recipe_root_agent(agent_id: &str) -> bool {
    agent_id.starts_with(ROOT_PREFIX)
}

fn config(error: RecipeValidationError) -> OrchestratorError {
    OrchestratorError::config(
        ConfigReason::InvalidRecipe,
        format!("{}: {}", error.validation_path, error.message),
    )
}

/// Parameter errors keep the `validation_path=<path>: <message>` shape the host parses.
pub(crate) fn validation_error(error: RecipeValidationError) -> OrchestratorError {
    OrchestratorError::new(
        ErrorCode::InvalidInput,
        format!("validation_path={}: {}", error.validation_path, error.message),
    )
}

pub(crate) struct RecipeSet {
    by_id: BTreeMap<String, Arc<dyn TaskRecipe>>,
    roots: Vec<AgentDefinition>,
}

impl RecipeSet {
    pub(crate) fn empty() -> Self {
        Self { by_id: BTreeMap::new(), roots: Vec::new() }
    }

    /// Checks each recipe on its own and builds one `Primary` root agent per recipe. The root
    /// makes no model calls; `context_limit_tokens` keeps compaction from dropping tool results
    /// the recipe reads back from its transcript.
    pub(crate) fn new(
        recipes: Vec<Arc<dyn TaskRecipe>>,
        context_limit_tokens: usize,
    ) -> Result<Self, OrchestratorError> {
        let mut by_id = BTreeMap::new();
        let mut roots = Vec::new();
        for recipe in recipes {
            let meta = recipe.metadata();
            if meta.id.trim().is_empty() || meta.version == 0 || meta.max_steps == 0 {
                return Err(config(validation(
                    "id",
                    "recipe id, version and max_steps must be valid",
                )));
            }
            validate_recipe_schema(&meta.params_schema).map_err(config)?;
            roots.push(root_agent(&meta, context_limit_tokens));
            if by_id.insert(meta.id.clone(), recipe).is_some() {
                return Err(config(validation(
                    "id",
                    &format!("duplicate recipe id '{}'", meta.id),
                )));
            }
        }
        Ok(Self { by_id, roots })
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    pub(crate) fn get(&self, id: &str) -> Option<&Arc<dyn TaskRecipe>> {
        self.by_id.get(id)
    }

    /// The recipe a root agent runs, when `agent_id` is a recipe root.
    pub(crate) fn for_agent(&self, agent_id: &str) -> Option<&Arc<dyn TaskRecipe>> {
        self.get(agent_id.strip_prefix(ROOT_PREFIX)?)
    }

    pub(crate) fn metadata(&self) -> Vec<RecipeMetadata> {
        self.by_id.values().map(|r| r.metadata()).collect()
    }

    pub(crate) fn root_agents(&self) -> &[AgentDefinition] {
        &self.roots
    }

    /// Outline references must name tools and agents that exist. `agents` are the host's own.
    pub(crate) fn validate_references(
        &self,
        tools: &HashSet<String>,
        agents: &HashSet<String>,
    ) -> Result<(), OrchestratorError> {
        for recipe in self.by_id.values() {
            for (index, step) in recipe.metadata().outline.iter().enumerate() {
                let path = format!("outline[{index}]");
                let (declared, other) = match step.kind {
                    RecipeStepKind::Tool => (&step.host_tools, &step.sub_agents),
                    RecipeStepKind::Agent => (&step.sub_agents, &step.host_tools),
                };
                if declared.is_empty() || !other.is_empty() {
                    return Err(config(validation(
                        &path,
                        "tool steps declare only HostTools and agent steps declare only Sub-Agents",
                    )));
                }
                for tool in &step.host_tools {
                    if !tools.contains(tool) && !RESERVED_TOOL_NAMES.contains(&tool.as_str()) {
                        return Err(OrchestratorError::config(
                            ConfigReason::UnknownTool,
                            format!(
                                "{path}.host_tools.{tool}: recipe outline references an unregistered HostTool"
                            ),
                        ));
                    }
                }
                for agent in &step.sub_agents {
                    if !agents.contains(agent) {
                        return Err(config(validation(
                            &format!("{path}.sub_agents.{agent}"),
                            "recipe outline references an unregistered Sub-Agent",
                        )));
                    }
                }
            }
        }
        Ok(())
    }
}

fn root_agent(meta: &RecipeMetadata, context_limit_tokens: usize) -> AgentDefinition {
    let mut tools: BTreeSet<String> = meta
        .outline
        .iter()
        .flat_map(|step| step.host_tools.iter().cloned())
        .collect();
    let agents: BTreeSet<String> = meta
        .outline
        .iter()
        .flat_map(|step| step.sub_agents.iter().cloned())
        .collect();
    if meta.outline.iter().any(|s| s.kind == RecipeStepKind::Agent) {
        tools.insert("subagent".to_owned());
    }
    AgentDefinition::new(
        root_agent_id(&meta.id),
        RECIPE_PROVIDER,
        format!("{}@{}", meta.id, meta.version),
    )
    .with_mode(AgentMode::Primary)
    .with_description(format!("Runs the fixed recipe '{}'", meta.title))
    .with_allowed_tools(tools)
    .with_allowed_subagents(agents)
    .with_steps(meta.max_steps)
    .with_context_limit_tokens(context_limit_tokens)
}
