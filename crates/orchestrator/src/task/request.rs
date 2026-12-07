//! Inputs of the `Tasks` handle.
use super::{ScopeFilter, TaskScope, TaskSource, TaskStatus};
use crate::ArtifactInput;

#[derive(Debug, Clone, PartialEq)]
pub struct TaskRecipeRequest {
    pub id: String,
    pub params: serde_json::Value,
}

#[derive(Debug)]
pub struct CreateTask {
    pub title: String,
    pub instructions: String,
    /// `None`: `OrchestratorConfig::default_root_agent`, else the first `Primary` agent by id.
    pub root_agent: Option<String>,
    pub source: TaskSource,
    pub scope: TaskScope,
    /// With a key, an unfinished Task of the same key is returned instead of a new one.
    pub dedupe_key: Option<String>,
    pub references: Vec<String>,
    pub schedule_id: Option<String>,
    /// Submit the first turn into this session instead of creating one.
    pub existing_session_id: Option<String>,
    /// Staged and attached to the first turn in the same transaction.
    pub input_artifacts: Vec<ArtifactInput>,
    pub recipe: Option<TaskRecipeRequest>,
}

impl CreateTask {
    pub fn new(title: impl Into<String>, instructions: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            instructions: instructions.into(),
            root_agent: None,
            source: TaskSource::Api,
            scope: TaskScope::default(),
            dedupe_key: None,
            references: Vec::new(),
            schedule_id: None,
            existing_session_id: None,
            input_artifacts: Vec::new(),
            recipe: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct TaskFilter {
    pub status: Option<TaskStatus>,
    pub agent_id: Option<String>,
    pub dedupe_key: Option<String>,
    /// Only unfinished Tasks (`queued`, `running`, `waiting`).
    pub active_only: bool,
    pub source: Option<TaskSource>,
    pub scope: ScopeFilter,
    /// Case-insensitive match on id, title, instructions or agent id.
    pub query: Option<String>,
    /// Clamped to `1..=RuntimeConfig::page_size`.
    pub limit: Option<u32>,
    /// Opaque cursor from the previous page.
    pub cursor: Option<String>,
    /// Tasks to skip, for numbered pages. Ignored when `cursor` is set.
    pub offset: Option<u64>,
}

/// Verdict an operator reached for a tool whose outcome was unknown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StuckToolDecision {
    /// The tool left no effect; the agent sees a technical error and decides what to do.
    NoEffect { evidence: String },
    /// The tool completed; `result_text` becomes the result the agent receives.
    Completed {
        tool_call_id: String,
        result_text: String,
        evidence: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolveStuckTool {
    /// Child session when the tool belongs to a subagent; `None` is the Task's active session.
    pub session_id: Option<String>,
    pub invocation_id: String,
    pub operator_id: String,
    pub decision: StuckToolDecision,
}
