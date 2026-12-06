//! Task events carried by the shared feed.
use super::{Task, TaskStatus};
use crate::{ExecutionEvent, ScheduleView};

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum TaskEvent {
    Created {
        task: Task,
    },
    Progress {
        task_id: String,
        owner_id: String,
        workspace_id: String,
        status: TaskStatus,
        active_subagent: Option<String>,
        active_tool: Option<String>,
        progress_summary: Option<String>,
        timestamp_ms: i64,
    },
    /// An execution event of the Task's session family.
    Execution {
        task_id: String,
        owner_id: String,
        workspace_id: String,
        event: ExecutionEvent,
    },
    Terminal {
        task: Task,
    },
    Deleted {
        task_id: String,
        session_id: String,
        owner_id: String,
        workspace_id: String,
        timestamp_ms: i64,
    },
    FollowupQueued {
        task_id: String,
        followup_id: String,
        owner_id: String,
        workspace_id: String,
    },
    /// A `notify_only` schedule came due. `schedule` is the state after firing.
    ReminderDue {
        schedule: ScheduleView,
    },
    /// A `spawn_task` schedule came due and created `spawned_task_id`.
    ScheduleTriggered {
        schedule: ScheduleView,
        spawned_task_id: String,
    },
}

impl TaskEvent {
    pub fn owner_and_workspace(&self) -> (&str, &str) {
        match self {
            Self::Created { task } | Self::Terminal { task } => {
                (&task.owner_id, &task.workspace_id)
            }
            Self::Progress {
                owner_id,
                workspace_id,
                ..
            }
            | Self::Execution {
                owner_id,
                workspace_id,
                ..
            }
            | Self::Deleted {
                owner_id,
                workspace_id,
                ..
            }
            | Self::FollowupQueued {
                owner_id,
                workspace_id,
                ..
            } => (owner_id, workspace_id),
            Self::ReminderDue { schedule } | Self::ScheduleTriggered { schedule, .. } => {
                (&schedule.owner_id, &schedule.workspace_id)
            }
        }
    }
}
