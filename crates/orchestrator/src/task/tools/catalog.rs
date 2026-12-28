//! JSON Schema of the `task_*` and `reminder_*` tools. The `target_agent` enum lists only the
//! agents a caller may pick as a Task root (`Tasks::available_agents`).
use super::TaskToolSpec;
use crate::task::AgentCatalogEntry;
use serde_json::{Value, json};

pub(crate) const TOOL_TASK_CREATE: &str = "task_create";
pub(crate) const TOOL_TASK_FOLLOWUP: &str = "task_followup";
pub(crate) const TOOL_TASK_LIST: &str = "task_list";
pub(crate) const TOOL_TASK_DETAIL: &str = "task_detail";
pub(crate) const TOOL_TASK_CANCEL: &str = "task_cancel";
pub(crate) const TOOL_TASK_DELETE: &str = "task_delete";
pub(crate) const TOOL_REMINDER_CREATE: &str = "reminder_create";
pub(crate) const TOOL_REMINDER_LIST: &str = "reminder_list";
pub(crate) const TOOL_REMINDER_COMPLETE: &str = "reminder_complete";
pub(crate) const TOOL_REMINDER_DELETE: &str = "reminder_delete";

/// Every tool name of the catalog, in the order `definitions` returns them.
pub(crate) const NAMES: [&str; 10] = [
    TOOL_TASK_CREATE,
    TOOL_TASK_FOLLOWUP,
    TOOL_TASK_LIST,
    TOOL_TASK_DETAIL,
    TOOL_TASK_CANCEL,
    TOOL_TASK_DELETE,
    TOOL_REMINDER_CREATE,
    TOOL_REMINDER_LIST,
    TOOL_REMINDER_COMPLETE,
    TOOL_REMINDER_DELETE,
];

/// Definitions of all task and reminder tools; `agents` fills the `target_agent` enum.
pub fn definitions(agents: &[AgentCatalogEntry]) -> Vec<TaskToolSpec> {
    let mut specs = task_specs(agents);
    specs.extend(reminder_specs(agents));
    specs
}

fn task_specs(agents: &[AgentCatalogEntry]) -> Vec<TaskToolSpec> {
    let target_prop = build_target_agent_property(agents);
    let agent_guide = render_agent_selection_guide(agents);

    vec![
        TaskToolSpec {
            name: TOOL_TASK_CREATE.to_string(),
            description: format!(
                "Create and dispatch a background Task immediately (fire-and-forget, does NOT wait for completion). \
                 The task will run asynchronously in the background and appear on the Task View UI.{agent_guide}"
            ),
            parameters: json!({
                "type": "object",
                "required": ["title", "prompt"],
                "properties": {
                    "title": {
                        "type": "string",
                        "description": "Concise human-readable title shown on the Task View UI card."
                    },
                    "prompt": {
                        "type": "string",
                        "description": "Detailed instruction or objective for the background agent to execute."
                    },
                    "target_agent": target_prop,
                    "related_wiki_links": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional list of related Obsidian [[WikiLinks]]."
                    }
                },
                "additionalProperties": false
            }),
        },
        TaskToolSpec {
            name: TOOL_TASK_FOLLOWUP.to_string(),
            description: "Send a follow-up instruction to an existing background Task. If the Task is currently running, the instruction is queued and automatically submitted as soon as the current turn completes.".to_string(),
            parameters: json!({
                "type": "object",
                "required": ["task_id", "prompt"],
                "properties": {
                    "task_id": {
                        "type": "string",
                        "description": "ID of the existing Task."
                    },
                    "prompt": {
                        "type": "string",
                        "description": "Additional instruction to send to the Task session."
                    }
                },
                "additionalProperties": false
            }),
        },
        TaskToolSpec {
            name: TOOL_TASK_LIST.to_string(),
            description: "List background Tasks and their live status/progress summary on the Task View UI.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "status": {
                        "type": "string",
                        "enum": ["queued", "running", "waiting", "completed", "failed", "cancelled", "interrupted", "stopped", "all"],
                        "description": "Optional status filter (defaults to 'all')."
                    },
                    "limit": {
                        "type": "integer",
                        "description": "Maximum number of tasks to return (1..=50, default 10)."
                    }
                },
                "additionalProperties": false
            }),
        },
        TaskToolSpec {
            name: TOOL_TASK_DETAIL.to_string(),
            description: "Get detailed execution state of a background Task, including Root Agent and Subagent sessions, step/token usage summary, tool invocations, and follow-up queue.".to_string(),
            parameters: json!({
                "type": "object",
                "required": ["task_id"],
                "properties": {
                    "task_id": {
                        "type": "string",
                        "description": "ID of the Task to inspect."
                    },
                    "include_messages": {
                        "type": "boolean",
                        "description": "Whether to include recent conversation messages of Root and Subagent sessions (default false)."
                    }
                },
                "additionalProperties": false
            }),
        },
        TaskToolSpec {
            name: TOOL_TASK_CANCEL.to_string(),
            description: "Cancel a running or queued background Task and clear its pending follow-ups.".to_string(),
            parameters: json!({
                "type": "object",
                "required": ["task_id"],
                "properties": {
                    "task_id": {
                        "type": "string",
                        "description": "ID of the Task to cancel."
                    }
                },
                "additionalProperties": false
            }),
        },
        TaskToolSpec {
            name: TOOL_TASK_DELETE.to_string(),
            description: "Permanently delete a background Task record, its follow-ups, and its underlying agent session.".to_string(),
            parameters: json!({
                "type": "object",
                "required": ["task_id"],
                "properties": {
                    "task_id": {
                        "type": "string",
                        "description": "ID of the Task to delete."
                    }
                },
                "additionalProperties": false
            }),
        },
    ]
}

fn reminder_specs(agents: &[AgentCatalogEntry]) -> Vec<TaskToolSpec> {
    let target_prop = build_target_agent_property(agents);

    vec![
        TaskToolSpec {
            name: TOOL_REMINDER_CREATE.to_string(),
            description: "Create a user reminder notification (`notify_only`) or a scheduled background agent task (`spawn_task`) triggered at `due_at`, after `delay_seconds`, or on a `repeat_cron` schedule.".to_string(),
            parameters: json!({
                "type": "object",
                "required": ["title"],
                "properties": {
                    "title": {
                        "type": "string",
                        "description": "Title of the reminder or scheduled task."
                    },
                    "due_at": {
                        "type": "string",
                        "description": "ISO-8601 timestamp for one-shot trigger (e.g. '2026-10-22T09:00:00+07:00')."
                    },
                    "delay_seconds": {
                        "type": "integer",
                        "description": "Optional relative delay in seconds from now (alternative to due_at)."
                    },
                    "repeat_cron": {
                        "type": "string",
                        "description": "Optional 5-field or 6-field cron expression for recurring schedules (e.g. '0 7 * * *'). Day of week: 0 or 7 = Sunday, 1 = Monday, '1-5' = Monday to Friday."
                    },
                    "priority": {
                        "type": "string",
                        "enum": ["low", "medium", "high"],
                        "description": "Priority level (default 'medium')."
                    },
                    "notes": {
                        "type": "string",
                        "description": "Detailed notes for the reminder, or the prompt to execute when action_kind='spawn_task'."
                    },
                    "related_wiki_links": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional list of [[WikiLinks]] attached to this reminder/schedule."
                    },
                    "action_kind": {
                        "type": "string",
                        "enum": ["notify_only", "spawn_task"],
                        "description": "Whether to only notify the user ('notify_only', default) or automatically spawn a background agent Task ('spawn_task')."
                    },
                    "target_agent": target_prop
                },
                "additionalProperties": false
            }),
        },
        TaskToolSpec {
            name: TOOL_REMINDER_LIST.to_string(),
            description: "List upcoming or completed reminders and scheduled tasks.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "status": {
                        "type": "string",
                        "enum": ["pending", "active", "paused", "completed", "cancelled", "all"],
                        "description": "Filter by status (default 'pending')."
                    },
                    "from_date": {
                        "type": "string",
                        "description": "Optional ISO-8601 lower bound."
                    },
                    "to_date": {
                        "type": "string",
                        "description": "Optional ISO-8601 upper bound."
                    },
                    "limit": {
                        "type": "integer",
                        "description": "Max items to return (default 20)."
                    }
                },
                "additionalProperties": false
            }),
        },
        TaskToolSpec {
            name: TOOL_REMINDER_COMPLETE.to_string(),
            description: "Mark a reminder or schedule as completed.".to_string(),
            parameters: json!({
                "type": "object",
                "required": ["reminder_id"],
                "properties": {
                    "reminder_id": {
                        "type": "string",
                        "description": "ID of the reminder/schedule to mark completed."
                    },
                    "resolution_note": {
                        "type": "string",
                        "description": "Optional completion note."
                    }
                },
                "additionalProperties": false
            }),
        },
        TaskToolSpec {
            name: TOOL_REMINDER_DELETE.to_string(),
            description: "Delete a reminder or schedule.".to_string(),
            parameters: json!({
                "type": "object",
                "required": ["reminder_id"],
                "properties": {
                    "reminder_id": {
                        "type": "string",
                        "description": "ID of the reminder/schedule to delete."
                    }
                },
                "additionalProperties": false
            }),
        },
    ]
}

fn render_agent_selection_guide(agents: &[AgentCatalogEntry]) -> String {
    if agents.is_empty() {
        return String::new();
    }
    let mut lines = vec!["\nAvailable `target_agent` options:".to_string()];
    for entry in agents {
        lines.push(format!("- `{}`: {}", entry.agent_id, entry.description));
    }
    lines.join("\n")
}

fn build_target_agent_property(agents: &[AgentCatalogEntry]) -> Value {
    if agents.is_empty() {
        return json!({
            "type": "string",
            "description": "Target primary agent ID (e.g. 'daily_root' or 'wiki_root')."
        });
    }
    let enum_vals: Vec<&str> = agents.iter().map(|a| a.agent_id.as_str()).collect();
    let desc: Vec<String> = agents
        .iter()
        .map(|a| format!("'{}': {}", a.agent_id, a.description))
        .collect();
    json!({
        "type": "string",
        "enum": enum_vals,
        "description": format!(
            "Select which specialist agent should run this task: {}",
            desc.join("; ")
        )
    })
}
