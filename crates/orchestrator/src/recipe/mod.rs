//! Deterministic task recipes: a fixed sequence of tool and sub-agent steps whose next move is
//! decided by pure code from the transcript. The host declares recipes on the builder; the
//! runtime that plays them is internal.
use crate::{ModelMessage, ModelToolCall};
use serde::{Deserialize, Serialize};
use serde_json::Value;

mod gateway;
mod schema;
mod set;
mod view;

pub(crate) use gateway::RecipeProviderRuntime;
pub use schema::{validate_recipe_params, validate_recipe_schema};
pub use set::is_recipe_root_agent;
pub(crate) use set::{RECIPE_PROVIDER, RecipeSet, root_agent_id, validation_error};
pub(crate) use view::{build_view, model_transcript};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecipeStepKind {
    Tool,
    Agent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipeStepOutline {
    pub title: String,
    pub kind: RecipeStepKind,
    #[serde(default)]
    pub repeat: bool,
    /// HostTools explicitly used by this step. `build()` checks them against the tools given.
    #[serde(default)]
    pub host_tools: Vec<String>,
    /// Sub-Agent definitions explicitly used by this step.
    #[serde(default)]
    pub sub_agents: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecipeMetadata {
    pub id: String,
    pub version: u32,
    pub title: String,
    pub description: String,
    pub params_schema: Value,
    pub outline: Vec<RecipeStepOutline>,
    pub max_steps: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipeProgress {
    pub current_step: Option<usize>,
    pub completed_steps: Vec<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_items: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_items: Option<usize>,
    pub summary: Option<String>,
    pub stop_reason: Option<String>,
    pub failed_step: Option<usize>,
}

/// Recipe identity, inputs, outline and transcript-derived progress of a Task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRecipeView {
    pub id: String,
    pub version: u32,
    pub title: String,
    pub params: Value,
    pub outline: Vec<RecipeStepOutline>,
    pub progress: RecipeProgress,
}

/// A parameter or registration problem. `validation_path` names the offending field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecipeValidationError {
    pub validation_path: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecipeDecision {
    ToolCalls(Vec<ModelToolCall>),
    Complete(String),
    Failed {
        stop_reason: String,
        failed_step: usize,
    },
}

/// A registered deterministic recipe. Implementations must be pure: the transcript is the
/// durable cursor, and equal params/transcripts must produce equal decisions and progress.
pub trait TaskRecipe: Send + Sync {
    fn metadata(&self) -> RecipeMetadata;
    fn validate_params(&self, params: &Value) -> Result<Value, RecipeValidationError>;
    /// Optional concise task title derived from validated parameters. The default keeps the
    /// registered recipe title/version for recipes without a useful parameter summary.
    fn title_for_params(&self, _params: &Value) -> Option<String> {
        None
    }
    fn next(&self, params: &Value, transcript: &[ModelMessage]) -> RecipeDecision;
    fn progress(&self, params: &Value, transcript: &[ModelMessage]) -> RecipeProgress;
}

pub(super) fn validation(path: &str, message: &str) -> RecipeValidationError {
    RecipeValidationError {
        validation_path: path.into(),
        message: message.into(),
    }
}

#[cfg(test)]
mod tests;
