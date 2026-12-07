//! Task and followup records as the host reads them.
use super::{FollowupStatus, TaskSource, TaskStatus};
use crate::{FamilySnapshot, FamilyArtifact};
use serde::{Deserialize, Serialize};

/// A unit of background work that owns one root session. Times are unix milliseconds from the
/// `Clock` port.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub owner_id: String,
    pub workspace_id: String,
    pub title: String,
    pub instructions: String,
    /// Root agent of the Task.
    pub agent_id: String,
    pub source: TaskSource,
    pub schedule_id: Option<String>,
    /// At most one unfinished Task carries a given key.
    pub dedupe_key: Option<String>,
    pub session_id: String,
    /// Session that owns `latest_turn_id`; differs from `session_id` once a followup session exists.
    pub active_session_id: String,
    pub followup_session_id: Option<String>,
    pub latest_turn_id: Option<String>,
    pub status: TaskStatus,
    pub active_subagent: Option<String>,
    pub active_tool: Option<String>,
    pub progress_summary: Option<String>,
    pub output_preview: Option<String>,
    /// Opaque strings the host attaches (for example wiki paths); never interpreted here.
    pub references: Vec<String>,
    pub wait_reason: Option<String>,
    pub next_attempt_at: Option<i64>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub updated_at: i64,
    pub finished_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Followup {
    pub id: String,
    pub task_id: String,
    pub text: String,
    pub source: TaskSource,
    pub status: FollowupStatus,
    pub submitted_turn_id: Option<String>,
    pub created_at: i64,
    pub submitted_at: Option<i64>,
}

/// Everything the host shows on a Task detail screen: the record, its followups, the canonical
/// state of the session family and the artifacts its agents produced.
#[derive(Debug, Clone)]
pub struct TaskDetail {
    pub task: Task,
    pub followups: Vec<Followup>,
    pub family: Option<FamilySnapshot>,
    pub artifacts: Vec<FamilyArtifact>,
    /// Set for a recipe Task: its parameters, outline and progress read from the recipe session.
    pub recipe: Option<crate::TaskRecipeView>,
}

/// An agent a caller may pick as the root of a Task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentCatalogEntry {
    pub agent_id: String,
    pub description: String,
}
