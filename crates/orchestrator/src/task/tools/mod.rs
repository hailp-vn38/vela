//! Catalog of the task and reminder tools. An agent that lists these names in `allowed_tools`
//! gets them without the host registering anything; any other caller (a voice channel, an HTTP
//! handler) reaches the same handlers through [`TaskTools::call_raw`].
mod catalog;

pub use crate::run::TaskTools;
pub use catalog::definitions;
pub(crate) use catalog::*;

/// Model-facing definition of one tool.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskToolSpec {
    pub name: String,
    pub description: String,
    /// JSON Schema (object) of the arguments.
    pub parameters: serde_json::Value,
}

/// Failure of a tool call; `code()` and `message()` come from [`crate::OrchestratorError`].
pub type TaskToolError = crate::OrchestratorError;
